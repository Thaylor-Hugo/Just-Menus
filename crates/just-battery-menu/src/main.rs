mod backend;
mod config;
mod i18n;
mod ui;

use clap::{Args, Parser, Subcommand};
use config::AppConfig;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "Just-Battery-Menu",
    about = "Menu de bateria, perfil de energia e brilho customizável em GTK4 + Relm4"
)]
struct Cli {
    /// Dispositivo de backlight em /sys/class/backlight/
    #[arg(long, global = true)]
    device: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Default)]
struct GuiArgs {
    /// Posição na tela: top-right, top-left, bottom-right, bottom-left, center
    #[arg(long)]
    anchor: Option<String>,
    #[arg(long)]
    margin_top: Option<i32>,
    #[arg(long)]
    margin_right: Option<i32>,
    #[arg(long)]
    margin_bottom: Option<i32>,
    #[arg(long)]
    margin_left: Option<i32>,
}

#[derive(Subcommand)]
enum Command {
    /// Abre a interface gráfica (padrão quando nenhum subcomando é passado)
    Gui(GuiArgs),
    /// Exibe status atual de bateria, brilho, perfil e modo conservação
    Status,
    /// Lê ou ajusta o brilho da tela (0-100%)
    Brightness {
        /// Novo brilho em porcentagem (se omitido, apenas imprime o atual)
        percent: Option<u8>,
    },
    /// Lê ou altera o perfil de energia (power-saver, balanced, performance)
    Profile {
        /// Novo perfil (se omitido, apenas imprime o ativo)
        name: Option<String>,
    },
    /// Lê ou altera o modo de conservação de bateria (on/off)
    Conservation {
        /// "on" ou "off" (se omitido, apenas imprime o estado)
        state: Option<String>,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let device = cli.device.clone();

    match cli.command {
        None => launch_gui(GuiArgs::default(), device),
        Some(Command::Gui(args)) => launch_gui(args, device),
        Some(cmd) => {
            let runtime = tokio::runtime::Runtime::new()?;
            runtime.block_on(run_cli(cmd, device))?;
        }
    }

    Ok(())
}

fn launch_gui(args: GuiArgs, device: Option<String>) {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        // SAFETY: chamado na main thread antes de iniciar qualquer thread do tokio ou GTK.
        unsafe {
            std::env::set_var("GDK_BACKEND", "wayland");
        }
    }

    let mut config = AppConfig::load();
    if let Some(d) = device {
        config.backlight_device = d;
    }
    if let Some(anchor) = args.anchor {
        config.anchor = anchor;
    }
    if let Some(top) = args.margin_top {
        config.margin_top = top;
    }
    if let Some(right) = args.margin_right {
        config.margin_right = right;
    }
    if let Some(bottom) = args.margin_bottom {
        config.margin_bottom = bottom;
    }
    if let Some(left) = args.margin_left {
        config.margin_left = left;
    }

    ui::run_gui(config);
}

async fn run_cli(command: Command, device: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = AppConfig::load();
    if let Some(d) = device {
        config.backlight_device = d;
    }

    let conn = backend::connect_system().await?;
    let preferred = if config.backlight_device.is_empty() {
        None
    } else {
        Some(config.backlight_device.as_str())
    };

    match command {
        Command::Gui(_) => unreachable!(),
        Command::Status => {
            let snap = backend::collect_snapshot(&conn, &config).await;
            if let Some(bat) = snap.battery {
                println!("Bateria: {:.0}% ({:?})", bat.percentage, bat.state);
            } else {
                println!("Bateria: não detectada");
            }
            if let Some(bri) = snap.brightness {
                println!("Brilho: {}% ({}/{}, {})", bri.percent(), bri.current, bri.max, bri.device);
            } else {
                println!("Brilho: não disponível");
            }
            if let Some(p) = snap.power {
                println!("Perfil: {} (disponíveis: {})", p.active_profile, p.available_profiles.join(", "));
            } else {
                println!("Perfil: indisponível");
            }
            if let Some(c) = snap.conservation {
                println!("Conservação: {}", if c.enabled { "on" } else { "off" });
            }
        }
        Command::Brightness { percent } => match percent {
            Some(pct) => {
                let info = backend::backlight::set_brightness_percent(&conn, preferred, pct).await?;
                println!("Brilho ajustado para {}% ({})", info.percent(), info.device);
            }
            None => {
                let info = backend::backlight::read_brightness(preferred)
                    .ok_or("Nenhum dispositivo de brilho encontrado")?;
                println!("{}%", info.percent());
            }
        },
        Command::Profile { name } => match name {
            Some(profile) => {
                backend::power::set_power_profile(&conn, &profile).await?;
                println!("Perfil alterado para {profile}");
            }
            None => {
                let info = backend::power::read_power_profiles(&conn).await?;
                println!("{}", info.active_profile);
            }
        },
        Command::Conservation { state } => match state {
            Some(s) => {
                let enabled = match s.to_lowercase().as_str() {
                    "on" | "1" | "true" => true,
                    "off" | "0" | "false" => false,
                    _ => return Err("Use 'on' ou 'off'".into()),
                };
                backend::conservation::set_conservation(
                    &config.conservation_path,
                    &config.conservation_on_cmd,
                    &config.conservation_off_cmd,
                    enabled,
                )?;
                println!("Conservação: {}", if enabled { "on" } else { "off" });
            }
            None => {
                let info = backend::conservation::read_conservation(&config.conservation_path)
                    .ok_or("Modo de conservação não disponível neste hardware")?;
                println!("{}", if info.enabled { "on" } else { "off" });
            }
        },
    }

    Ok(())
}
