mod config;
mod dbus;
mod i18n;
mod ui;

use std::io::{self, Write};
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use config::AppConfig;
use dbus::agent::{AgentError, AgentEvent, register_agent, unregister_agent};
use dbus::bluetooth::{BluetoothDevice, BluetoothManager};
use futures::StreamExt;
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;
use zbus::MatchRule;

#[derive(Parser)]
#[command(
    name = "Just-Bluetooth-Menu",
    about = "Menu Bluetooth customizável em GTK4 + Relm4"
)]
struct Cli {
    /// Adaptador Bluetooth preferido (ex: hci0 ou caminho D-Bus)
    #[arg(long, global = true)]
    adapter: Option<String>,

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
    /// Lista adaptadores e dispositivos Bluetooth conhecidos/descobertos
    List,
    /// Liga ou desliga o rádio Bluetooth
    Power {
        /// "on" ou "off"
        state: String,
    },
    /// Faz um scan temporário e lista os dispositivos encontrados
    Scan {
        /// Duração do scan em segundos
        #[arg(long, default_value_t = 5)]
        duration: u64,
    },
    /// Configura a visibilidade (Discoverable) do adaptador
    Discoverable {
        /// "on", "off" ou "temp"
        mode: String,
        /// Timeout em segundos (0 = infinito)
        #[arg(long)]
        timeout: Option<u32>,
    },
    /// Altera o nome (Alias) do adaptador ou de um dispositivo pareado
    Rename {
        /// Novo nome (Alias)
        alias: String,
        /// MAC ou nome do dispositivo (se omitido, renomeia o adaptador)
        #[arg(long)]
        device: Option<String>,
    },
    /// Conecta a um dispositivo por MAC ou nome
    Connect { target: String },
    /// Desconecta um dispositivo por MAC ou nome
    Disconnect { target: String },
    /// Pareia com um dispositivo (com suporte interativo a PIN/Passkey)
    Pair {
        target: String,
        /// Não marcar como Trusted automaticamente após parear
        #[arg(long)]
        no_trust: bool,
    },
    /// Remove (esquece) um dispositivo pareado
    Remove { target: String },
    /// Marca ou desmarca um dispositivo como confiável (Trusted)
    Trust {
        target: String,
        /// "on" ou "off"
        state: String,
    },
    /// Bloqueia ou desbloqueia um dispositivo (Blocked)
    Block {
        target: String,
        /// "on" ou "off"
        state: String,
    },
    /// Emite JSON contínuo de status para módulo custom/bluetooth da Waybar
    Waybar,
    /// Escuta eventos D-Bus do BlueZ em tempo real
    Watch,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let adapter = cli.adapter.clone();

    match cli.command {
        None => launch_gui(GuiArgs::default(), adapter),
        Some(Command::Gui(args)) => launch_gui(args, adapter),
        Some(cmd) => {
            let runtime = tokio::runtime::Runtime::new()?;
            runtime.block_on(run_cli(cmd, adapter.as_deref()))?;
        }
    }

    Ok(())
}

fn launch_gui(args: GuiArgs, adapter: Option<String>) {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        // SAFETY: chamado na main thread antes de iniciar qualquer thread do tokio ou GTK.
        unsafe {
            std::env::set_var("GDK_BACKEND", "wayland");
        }
    }

    let mut config = AppConfig::load();
    if let Some(a) = adapter {
        config.preferred_adapter = a;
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

async fn run_cli(
    command: Command,
    preferred_adapter: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let connection = dbus::connect_system().await?;
    let manager = BluetoothManager::new(connection, preferred_adapter).await?;

    match command {
        Command::Gui(_) => unreachable!(),
        Command::List => print_snapshot(&manager).await?,
        Command::Power { state } => {
            let powered = parse_on_off(&state)?;
            manager.set_powered(powered).await?;
            println!("Bluetooth {}.", if powered { "ligado" } else { "desligado" });
        }
        Command::Scan { duration } => {
            println!("Escaneando por {duration}s...");
            manager.start_discovery().await?;
            tokio::time::sleep(Duration::from_secs(duration)).await;
            let _ = manager.stop_discovery().await;
            print_snapshot(&manager).await?;
        }
        Command::Discoverable { mode, timeout } => match mode.to_lowercase().as_str() {
            "on" => {
                manager.set_discoverable(true, Some(timeout.unwrap_or(0))).await?;
                println!("Visibilidade ativada.");
            }
            "off" => {
                manager.set_discoverable(false, timeout).await?;
                println!("Visibilidade desativada.");
            }
            "temp" => {
                let secs = timeout.unwrap_or(120);
                manager.set_discoverable(true, Some(secs)).await?;
                println!("Visibilidade temporária ativada por {secs}s.");
            }
            _ => return Err(format!("Modo inválido '{mode}'. Use 'on', 'off' ou 'temp'.").into()),
        },
        Command::Rename { alias, device } => {
            if let Some(target) = device {
                let path = manager.resolve_device_path(&target).await?;
                manager.set_device_alias(path.as_ref(), &alias).await?;
                println!("Dispositivo renomeado para '{alias}'.");
            } else {
                manager.set_adapter_alias(&alias).await?;
                println!("Adaptador renomeado para '{alias}'.");
            }
        }
        Command::Connect { target } => {
            let path = manager.resolve_device_path(&target).await?;
            manager.connect_device(path.as_ref()).await?;
            println!("Conectado a '{target}'.");
        }
        Command::Disconnect { target } => {
            let path = manager.resolve_device_path(&target).await?;
            manager.disconnect_device(path.as_ref()).await?;
            println!("Desconectado de '{target}'.");
        }
        Command::Pair { target, no_trust } => {
            pair_interactive(&manager, &target, !no_trust).await?;
        }
        Command::Remove { target } => {
            let path = manager.resolve_device_path(&target).await?;
            manager.remove_device(path.as_ref()).await?;
            println!("Dispositivo '{target}' removido.");
        }
        Command::Trust { target, state } => {
            let trusted = parse_on_off(&state)?;
            let path = manager.resolve_device_path(&target).await?;
            manager.set_trusted(path.as_ref(), trusted).await?;
            println!("Trusted={trusted} aplicado a '{target}'.");
        }
        Command::Block { target, state } => {
            let blocked = parse_on_off(&state)?;
            let path = manager.resolve_device_path(&target).await?;
            manager.set_blocked(path.as_ref(), blocked).await?;
            println!("Blocked={blocked} aplicado a '{target}'.");
        }
        Command::Waybar => run_waybar_stream(&manager).await?,
        Command::Watch => watch_events(&manager).await?,
    }

    Ok(())
}

fn parse_on_off(value: &str) -> Result<bool, String> {
    match value.to_lowercase().as_str() {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err(format!("Estado inválido '{value}'. Use 'on' ou 'off'.")),
    }
}

async fn pair_interactive(
    manager: &BluetoothManager,
    target: &str,
    auto_trust: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = manager.resolve_device_path(target).await?;
    let (tx, mut rx) = mpsc::unbounded_channel();
    register_agent(manager.connection(), tx).await?;

    let agent_task = tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            handle_cli_agent_event(event).await;
        }
    });

    println!("Pareando com '{target}'...");
    let result = manager.pair_device(path.as_ref(), auto_trust).await;
    let _ = unregister_agent(manager.connection()).await;
    agent_task.abort();

    result?;
    println!("Pareamento concluído com '{target}'.");
    Ok(())
}

async fn handle_cli_agent_event(event: AgentEvent) {
    match event {
        AgentEvent::RequestConfirmation {
            device,
            passkey,
            responder,
        } => {
            let answer = prompt_line(&format!(
                "Confirmar código {passkey:06} para {}? [s/N]: ",
                device.as_str()
            ))
            .await;
            let ok = matches!(answer.to_lowercase().as_str(), "s" | "sim" | "y" | "yes");
            let _ = responder.send(if ok {
                Ok(())
            } else {
                Err(AgentError::Rejected("Rejeitado pelo usuário".to_string()))
            });
        }
        AgentEvent::RequestPinCode { device, responder } => {
            let pin = prompt_line(&format!("Digite o PIN para {}: ", device.as_str())).await;
            let _ = responder.send(if pin.is_empty() {
                Err(AgentError::Canceled("PIN vazio".to_string()))
            } else {
                Ok(pin)
            });
        }
        AgentEvent::RequestPasskey { device, responder } => {
            let raw = prompt_line(&format!("Digite a passkey numérica para {}: ", device.as_str())).await;
            let res = raw
                .parse::<u32>()
                .map_err(|_| AgentError::Rejected("Passkey inválida".to_string()));
            let _ = responder.send(res);
        }
        AgentEvent::DisplayPinCode { device, pincode } => {
            println!("Digite o PIN '{pincode}' no dispositivo {}", device.as_str());
        }
        AgentEvent::DisplayPasskey {
            device,
            passkey,
            entered,
        } => {
            println!(
                "Passkey {passkey:06} para {} (digitados: {entered})",
                device.as_str()
            );
        }
        AgentEvent::RequestAuthorization { device, responder } => {
            let answer =
                prompt_line(&format!("Autorizar pareamento com {}? [s/N]: ", device.as_str())).await;
            let ok = matches!(answer.to_lowercase().as_str(), "s" | "sim" | "y" | "yes");
            let _ = responder.send(if ok {
                Ok(())
            } else {
                Err(AgentError::Rejected("Não autorizado".to_string()))
            });
        }
        AgentEvent::AuthorizeService {
            device,
            uuid,
            responder,
        } => {
            let answer = prompt_line(&format!(
                "Autorizar serviço {uuid} em {}? [s/N]: ",
                device.as_str()
            ))
            .await;
            let ok = matches!(answer.to_lowercase().as_str(), "s" | "sim" | "y" | "yes");
            let _ = responder.send(if ok {
                Ok(())
            } else {
                Err(AgentError::Rejected("Serviço não autorizado".to_string()))
            });
        }
        AgentEvent::Cancel => println!("Pareamento cancelado pelo BlueZ."),
        AgentEvent::Release => {}
    }
}

async fn prompt_line(prompt: &str) -> String {
    let prompt = prompt.to_string();
    tokio::task::spawn_blocking(move || {
        print!("{prompt}");
        let _ = io::stdout().flush();
        let mut buf = String::new();
        let _ = io::stdin().read_line(&mut buf);
        buf.trim().to_string()
    })
    .await
    .unwrap_or_default()
}

async fn print_snapshot(manager: &BluetoothManager) -> zbus::Result<()> {
    let snap = manager.snapshot().await?;
    let Some(adapter) = snap.active_adapter else {
        println!("Nenhum adaptador Bluetooth encontrado.");
        return Ok(());
    };

    println!(
        "Adaptador: {} ({}) | Ligado: {} | Visível: {} | Scan: {} | Total adaptadores: {}",
        adapter.alias,
        adapter.address,
        if adapter.powered { "sim" } else { "não" },
        if adapter.discoverable { "sim" } else { "não" },
        if adapter.discovering { "sim" } else { "não" },
        snap.adapters.len()
    );

    if snap.devices.is_empty() {
        println!("Nenhum dispositivo encontrado.");
        return Ok(());
    }

    for dev in &snap.devices {
        println!("{}", format_device_line(dev));
    }

    Ok(())
}

fn format_device_line(dev: &BluetoothDevice) -> String {
    let marker = if dev.connected {
        "*"
    } else if dev.paired {
        "+"
    } else {
        " "
    };
    let rssi = dev
        .rssi
        .map(|r| format!(" {r} dBm"))
        .unwrap_or_default();
    let battery = dev
        .battery
        .map(|b| format!(" [{b}%]"))
        .unwrap_or_default();
    let state = if dev.connected {
        "conectado"
    } else if dev.paired {
        "pareado"
    } else {
        "disponível"
    };

    format!(
        "[{marker}] {:<24} {} ({state}{rssi}{battery})",
        dev.alias, dev.address
    )
}

async fn run_waybar_stream(manager: &BluetoothManager) -> Result<(), Box<dyn std::error::Error>> {
    print_waybar_json(manager).await;

    let om = manager.object_manager();
    let mut added = om.receive_interfaces_added().await?;
    let mut removed = om.receive_interfaces_removed().await?;

    let rule = MatchRule::builder()
        .msg_type(zbus::MessageType::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut props_stream =
        zbus::MessageStream::for_match_rule(rule, manager.connection(), None).await?;

    loop {
        tokio::select! {
            Some(_) = added.next() => print_waybar_json(manager).await,
            Some(_) = removed.next() => print_waybar_json(manager).await,
            Some(_) = props_stream.next() => print_waybar_json(manager).await,
        }
    }
}

async fn print_waybar_json(manager: &BluetoothManager) {
    let Ok(snap) = manager.snapshot().await else {
        return;
    };

    let (text, tooltip, class) = match snap.active_adapter {
        None => (
            "󰂲".to_string(),
            "Sem adaptador Bluetooth".to_string(),
            "disabled",
        ),
        Some(adapter) if !adapter.powered => (
            "󰂲".to_string(),
            format!("{} (desligado)", adapter.alias),
            "off",
        ),
        Some(adapter) => {
            let connected: Vec<&BluetoothDevice> =
                snap.devices.iter().filter(|d| d.connected).collect();
            let class = if adapter.discoverable {
                "discoverable"
            } else if !connected.is_empty() {
                "connected"
            } else {
                "on"
            };
            let text = if let Some(first) = connected.first() {
                match first.battery {
                    Some(b) => format!("󰂱 {} {b}%", first.alias),
                    None => format!("󰂱 {}", first.alias),
                }
            } else if adapter.discoverable {
                "󰂰".to_string()
            } else {
                "󰂯".to_string()
            };
            let tooltip = if connected.is_empty() {
                format!("{} ({})", adapter.alias, adapter.address)
            } else {
                let list: Vec<String> = connected
                    .iter()
                    .map(|d| match d.battery {
                        Some(b) => format!("{} ({b}%)", d.alias),
                        None => d.alias.clone(),
                    })
                    .collect();
                format!("{}\n{}", adapter.alias, list.join("\n"))
            };
            (text, tooltip, class)
        }
    };

    println!(
        "{{\"text\":\"{}\",\"tooltip\":\"{}\",\"class\":\"{}\"}}",
        json_escape(&text),
        json_escape(&tooltip),
        class
    );
    let _ = io::stdout().flush();
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::json_escape;

    #[test]
    fn json_escape_handles_quotes_newlines_and_control_chars() {
        assert_eq!(json_escape("Fone \"Pro\"\n\r\t\x07"), "Fone \\\"Pro\\\"\\n\\r\\t\\u0007");
    }
}

async fn watch_events(manager: &BluetoothManager) -> Result<(), Box<dyn std::error::Error>> {
    println!("Escutando eventos do BlueZ (Ctrl+C para sair)...");

    let om = manager.object_manager();
    let mut added = om.receive_interfaces_added().await?;
    let mut removed = om.receive_interfaces_removed().await?;

    let rule = MatchRule::builder()
        .msg_type(zbus::MessageType::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut props_stream = zbus::MessageStream::for_match_rule(
        rule,
        manager.connection(),
        None,
    )
    .await?;

    loop {
        tokio::select! {
            Some(sig) = added.next() => {
                if let Ok(args) = sig.args() {
                    let ifaces: Vec<&str> = args
                        .interfaces_and_properties
                        .keys()
                        .map(|k| k.as_ref())
                        .collect();
                    println!("[+Objeto] {} {:?}", args.object_path, ifaces);
                }
            }
            Some(sig) = removed.next() => {
                if let Ok(args) = sig.args() {
                    println!("[-Objeto] {} {:?}", args.object_path, args.interfaces);
                }
            }
            Some(Ok(msg)) = props_stream.next() => {
                let header = msg.header();
                let path = header.path().map(|p| p.as_str()).unwrap_or("?");
                if let Ok((iface, changed, _)) = msg.body().deserialize::<(String, std::collections::HashMap<String, zbus::zvariant::OwnedValue>, Vec<String>)>() {
                    let keys: Vec<&str> = changed.keys().map(String::as_str).collect();
                    println!("[Prop] {path} ({iface}) -> {keys:?}");
                }
            }
        }
    }
}
