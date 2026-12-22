//! Eine eigene, kurzlebige VIIPER-Instanz ohne Zugriff aus dem LAN.
use crate::{
    controls::{self, Sample},
    platform,
};
use anyhow::{Context, Result, bail, ensure};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::thread;
use std::time::{Duration, Instant};
use viiper_client::{DeviceCreateRequest, DeviceStream, ViiperClient};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

struct Server {
    process: platform::TestProcess,
    heartbeat: SyncSender<bool>,
}

impl Server {
    fn start(exe: &Path, dir: &Path, active: impl Fn() -> bool) -> Result<(Self, ViiperClient)> {
        let reservation = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = reservation.local_addr()?;
        let mut command = Command::new(exe);
        for (name, _) in std::env::vars_os() {
            if name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("VIIPER_")
            {
                command.env_remove(name);
            }
        }
        // VIIPER erzeugt sein eigenes Kennwort unter APPDATA und kann es auf stdout ausgeben.
        command
            .current_dir(dir)
            .env("APPDATA", dir)
            .args([
                "server",
                "--usb.addr=127.0.0.1:0",
                "--usb.report-buffer=0",
                "--api.require-localhost-auth=true",
                "--api.auto-attach-local-client=true",
                "--api.device-handler-connect-timeout=25s",
                "--log.level=error",
                "--update-notify=none",
                "--no-tray",
            ])
            .arg(format!("--api.addr={addr}"))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (heartbeat, watch) = mpsc::sync_channel(1);
        drop(reservation);
        let (process, job) = platform::launch(&mut command)
            .context("Windows konnte VIIPER nicht als Testprozess starten")?;
        let mut server = Self { process, heartbeat };
        // Auch wenn ein synchroner Aufruf hängen bleibt, endet der eigene Server.
        thread::spawn(move || {
            let mut deadline = Duration::from_secs(40);
            while let Ok(playing) = watch.recv_timeout(deadline) {
                // Weitere Geräte können beim Einrichten einige Sekunden brauchen.
                // Erst im Spiel gilt die kurze Frist für hängende Eingaben.
                if playing {
                    deadline = Duration::from_secs(2);
                }
            }
            drop(job);
        });
        let client = server.wait_ready(dir, addr, active)?;
        Ok((server, client))
    }

    fn wait_ready(
        &mut self,
        dir: &Path,
        addr: SocketAddr,
        active: impl Fn() -> bool,
    ) -> Result<ViiperClient> {
        let path = dir.join("VIIPER/viiper.key.txt");
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            ensure!(active(), "Die Sitzung wurde beendet.");
            ensure!(
                self.process.0.try_wait()?.is_none(),
                "VIIPER wurde beim Start beendet."
            );
            if let Ok(password) = std::fs::read_to_string(&path)
                && !password.trim().is_empty()
            {
                let client = ViiperClient::new_with_password(addr, password.trim().to_owned());
                if client.ping().is_ok() {
                    return Ok(client);
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        bail!(
            "VIIPER antwortet lokal nicht. Schließe eine zweite Testinstanz und versuche es erneut."
        )
    }
}

/// Ein Server pro Runde. Jedes Gamepad hat einen eigenen Bus und Eingabestrom.
pub struct Hub {
    client: ViiperClient,
    server: Server,
}

impl Hub {
    pub fn connect(exe: &Path, dir: &Path, active: impl Fn() -> bool) -> Result<Self> {
        let (server, client) = Server::start(exe, dir, active)?;
        Ok(Self { client, server })
    }

    pub fn attach(&self) -> Result<Controller<'_>> {
        let client = &self.client;
        let bus = client
            .bus_create(None)
            .context("Virtueller USB-Bus fehlt")?
            .bus_id;
        let request = DeviceCreateRequest {
            r#type: Some("xbox360".into()),
            id_vendor: None,
            id_product: None,
            device_specific: None,
        };
        let device = client.bus_device_add(bus, &request)
            .context("Kein Xbox-Controller. Prüfe usbip-win2 und starte Windows nach der Installation neu.")?.dev_id;
        let stream = client
            .connect_device(bus, &device)
            .context("Steuerung nicht verbunden")?;
        Ok(Controller {
            stream,
            hub: self,
            bus,
            device,
            verified: false,
        })
    }
}

pub struct Controller<'a> {
    stream: DeviceStream,
    hub: &'a Hub,
    bus: u32,
    device: String,
    verified: bool,
}

impl Controller<'_> {
    pub fn send(&mut self, input: Sample) -> Result<()> {
        let _ = self.hub.server.heartbeat.try_send(self.verified);
        self.stream
            .send(&input.report())
            .context("Die Verbindung zum Testcontroller ist abgebrochen")
    }

    pub fn verify(&mut self, before: controls::Slots, active: impl Fn() -> bool) -> Result<usize> {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            ensure!(active(), "Die Sitzung wurde beendet.");
            self.send(controls::PROBE)?;
            thread::sleep(Duration::from_millis(60));
            if let Some(slot) = controls::identify(before, platform::slots()) {
                self.send(Sample::default())?;
                for _ in 0..50 {
                    ensure!(active(), "Die Sitzung wurde beendet.");
                    thread::sleep(Duration::from_millis(20));
                    if platform::slots()[slot] == Some(Sample::default()) {
                        self.verified = true;
                        return Ok(slot);
                    }
                }
                bail!("Der Controller kehrt nicht in die Neutralstellung zurück.");
            }
        }
        bail!(
            "Kein neuer Xbox-Controller hat die Testbewegung bestätigt. Prüfe den Treiber und starte Windows nach der Installation neu."
        );
    }
}
impl Drop for Controller<'_> {
    fn drop(&mut self) {
        let _ = self.send(Sample::default());
        let _ = self
            .hub
            .client
            .bus_device_remove(self.bus, Some(&self.device));
        let _ = self.hub.client.bus_remove(Some(self.bus));
    }
}
