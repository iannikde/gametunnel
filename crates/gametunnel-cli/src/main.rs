//! Kommandozeile von GameTunnel.
//!
//! `gametunnel host` bietet Spielserver an, `gametunnel join <ID>` öffnet sie
//! beim Freund auf 127.0.0.N. Dazu Prüfungen für die Prüfpunkte 2 und 4.

mod checks;
mod host;
mod join;

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use gametunnel_core::profile::{self, GameProfile, PortList};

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
    Host {
        #[command(flatten)]
        game: GameArgs,
        /// Adresse des Spielservers. Standard: LAN-Adresse dieses Rechners.
        #[arg(long)]
        target_ip: Option<IpAddr>,
    },
    /// Einem Host beitreten und seine Server lokal öffnen.
    Join {
        /// Host-ID (Endpoint-ID des Hosts).
        host_id: iroh::EndpointId,
        #[command(flatten)]
        game: GameArgs,
        /// Lokale Adresse der Listener.
        #[arg(long, default_value = "127.0.0.2")]
        ip: Ipv4Addr,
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ProfileArg {
    Satisfactory,
    Minecraft,
    Valheim,
    Factorio,
    Terraria,
    Zomboid,
    Custom,
}

#[derive(Debug, clap::Args)]
struct GameArgs {
    /// Spielprofil.
    #[arg(long, value_enum, default_value = "satisfactory")]
    profile: ProfileArg,
    /// Ports für `--profile custom`, z. B. `tcp:25565,udp:2456-2457`.
    #[arg(long)]
    ports: Option<PortList>,
}

impl GameArgs {
    fn resolve(&self) -> Result<GameProfile> {
        let id = match self.profile {
            ProfileArg::Satisfactory => "satisfactory",
            ProfileArg::Minecraft => "minecraft",
            ProfileArg::Valheim => "valheim",
            ProfileArg::Factorio => "factorio",
            ProfileArg::Terraria => "terraria",
            ProfileArg::Zomboid => "zomboid",
            ProfileArg::Custom => {
                let Some(ports) = &self.ports else {
                    bail!("--profile custom braucht --ports, z. B. --ports tcp:25565");
                };
                return Ok(profile::custom_profile("Eigenes", ports.0.clone()));
            }
        };
        if self.ports.is_some() {
            bail!("--ports gilt nur mit --profile custom");
        }
        profile::find_builtin(id).context("Profil fehlt")
    }
}

fn config_dir(cli: &Cli) -> Result<PathBuf> {
    if let Some(dir) = &cli.config_dir {
        return Ok(dir.clone());
    }
    let base = dirs::config_dir().context("kein Konfigurationsordner gefunden")?;
    Ok(base.join("GameTunnel"))
}

fn init_logging(verbose: u8) {
    let default = match verbose {
        0 => "warn,gametunnel=info",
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
        Command::Host { game, target_ip } => host::run(&dir, game.resolve()?, *target_ip).await,
        Command::Join {
            host_id,
            game,
            ip,
            relay_only,
        } => join::run(&dir, *host_id, game.resolve()?, *ip, *relay_only).await,
        Command::CheckLoopback { last } => {
            checks::loopback(*last).await;
            Ok(())
        }
        Command::Relays => checks::relays(&dir).await,
    }
}

/// Öffnet den Endpoint mit dem Schlüssel und den Relays aus `dir`.
pub(crate) async fn open_endpoint(
    dir: &std::path::Path,
    accept: bool,
    relay_only: bool,
) -> Result<iroh::Endpoint> {
    use gametunnel_core::endpoint::{EndpointOptions, bind_endpoint, load_or_create_secret_key};
    use gametunnel_core::relays::RelaySettings;

    let secret_key = load_or_create_secret_key(&dir.join("key"))
        .with_context(|| format!("Schlüssel in {} nicht lesbar", dir.display()))?;
    let relays = RelaySettings::load_or_create(&dir.join("relays.toml"))?;
    let endpoint = bind_endpoint(EndpointOptions {
        secret_key,
        relay_mode: relays.relay_mode()?,
        accept,
        relay_only,
    })
    .await
    .context("Netzwerk-Endpoint nicht startbar")?;
    Ok(endpoint)
}

/// Wartet kurz, bis der Endpoint ein Heimat-Relay hat, und nennt es.
pub(crate) async fn home_relay(endpoint: &iroh::Endpoint) -> String {
    let online = tokio::time::timeout(std::time::Duration::from_secs(10), endpoint.online()).await;
    match (online, endpoint.addr().relay_urls().next()) {
        (Ok(()), Some(url)) => url.to_string(),
        _ => "keins erreichbar (nur direkte Wege)".to_owned(),
    }
}

/// Ports eines Profils als Text, z. B. „UDP 7777, TCP 7777“.
pub(crate) fn ports_text(profile: &GameProfile) -> String {
    profile
        .ports
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
