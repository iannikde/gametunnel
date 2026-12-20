//! Kommandozeile von GameTunnel.
//!
//! `gametunnel host` bietet Spielserver an, `gametunnel join <ID>` tritt einem
//! Host bei und öffnet dessen Server auf 127.0.0.N. Dazu Prüfungen für die
//! Prüfpunkte 2 und 4. Die Oberfläche nutzt denselben Kern.

mod checks;
mod host;
mod join;

use std::net::IpAddr;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use gametunnel_core::app::GameTunnel;
use gametunnel_core::config::ConfigDir;
use gametunnel_core::profile::{CUSTOM_PROFILE_ID, PortList};

#[derive(Debug, Parser)]
#[command(
    name = "gametunnel",
    version,
    about = "Spielserver ohne Portfreigabe mit Freunden teilen"
)]
struct Cli {
    /// Ordner für Schlüssel und Einstellungen (Standard: Konfigurationsordner des Nutzers).
    #[arg(long, global = true)]
    config_dir: Option<PathBuf>,

    /// Mehr Ausgaben (wiederholbar: -v, -vv).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Spielserver dieses Rechners für Freunde anbieten.
    Host(HostArgs),
    /// Einem Host beitreten und seine Server lokal öffnen.
    Join {
        /// Host-ID (Endpoint-ID des Hosts).
        host_id: iroh::EndpointId,
        /// Passwort des Hosts, nur beim ersten Mal nötig.
        #[arg(long)]
        password: Option<String>,
        /// Nur über Relays verbinden (Prüfpunkt 4: Geschwindigkeit der Relays).
        #[arg(long)]
        relay_only: bool,
    },
    /// Prüfpunkt 2: Funktionieren 127.0.0.2 bis 127.0.0.N ohne Einrichtung?
    CheckLoopback {
        #[arg(long, default_value_t = 10)]
        last: u8,
    },
    /// Prüfpunkt 4/5: Antwortzeiten der Relays aus relays.toml.
    Relays,
}

#[derive(Debug, clap::Args)]
pub struct HostArgs {
    /// Spielprofil eines Servers, der angeboten werden soll (wiederholbar).
    /// Ohne Angabe gelten die gespeicherten Server.
    #[arg(long, value_enum)]
    profile: Vec<ProfileArg>,
    /// Ports für `--profile custom`, z. B. `tcp:25565,udp:2456-2457`.
    #[arg(long)]
    ports: Option<PortList>,
    /// Passwort für neue Freunde festlegen.
    #[arg(long)]
    password: Option<String>,
    /// Anzeigename, den Freunde sehen.
    #[arg(long)]
    name: Option<String>,
    /// Adresse des Spielservers. Standard: LAN-Adresse dieses Rechners.
    #[arg(long)]
    target_ip: Option<IpAddr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ProfileArg {
    Satisfactory,
    Minecraft,
    Valheim,
    Factorio,
    Terraria,
    Zomboid,
    Custom,
}

impl ProfileArg {
    fn id(self) -> &'static str {
        match self {
            Self::Satisfactory => "satisfactory",
            Self::Minecraft => "minecraft",
            Self::Valheim => "valheim",
            Self::Factorio => "factorio",
            Self::Terraria => "terraria",
            Self::Zomboid => "zomboid",
            Self::Custom => CUSTOM_PROFILE_ID,
        }
    }
}

fn config_dir(cli: &Cli) -> Result<ConfigDir> {
    match &cli.config_dir {
        Some(dir) => Ok(ConfigDir::new(dir)),
        None => ConfigDir::default_location().context("kein Konfigurationsordner gefunden"),
    }
}

fn init_logging(verbose: u8) {
    let default = match verbose {
        0 => "warn",
        1 => "info,gametunnel_core=debug",
        _ => "debug",
    };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    init_logging(cli.verbose);
    let dir = config_dir(&cli)?;
    match &cli.command {
        Command::Host(args) => {
            if args.ports.is_some() && !args.profile.contains(&ProfileArg::Custom) {
                bail!("--ports gilt nur mit --profile custom");
            }
            let app = GameTunnel::start(dir).await?;
            let result = host::run(&app, args).await;
            app.shutdown().await;
            result
        }
        Command::Join {
            host_id,
            password,
            relay_only,
        } => {
            let app = GameTunnel::start_with(dir, *relay_only).await?;
            let result = join::run(&app, *host_id, password.as_deref()).await;
            app.shutdown().await;
            result
        }
        Command::CheckLoopback { last } => {
            checks::loopback(*last).await;
            Ok(())
        }
        Command::Relays => checks::relays(dir.path()).await,
    }
}

/// Wartet kurz, bis der Endpoint ein Heimat-Relay hat, und nennt es.
pub(crate) async fn home_relay(endpoint: &iroh::Endpoint) -> String {
    let online = tokio::time::timeout(std::time::Duration::from_secs(10), endpoint.online()).await;
    match (online, endpoint.addr().relay_urls().next()) {
        (Ok(()), Some(url)) => url.to_string(),
        _ => "keins erreichbar (nur direkte Wege)".to_owned(),
    }
}
