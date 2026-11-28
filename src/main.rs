mod dbus;

use std::time::Duration;

use clap::{Parser, Subcommand};
use dbus::bluetooth::{BluetoothDevice, BluetoothManager};
use futures::StreamExt;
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

#[derive(Subcommand)]
enum Command {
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
    /// Escuta eventos D-Bus do BlueZ em tempo real
    Watch,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::List);

    let connection = dbus::connect_system().await?;
    let manager = BluetoothManager::new(connection, cli.adapter.as_deref()).await?;

    match command {
        Command::List => print_snapshot(&manager).await?,
        Command::Power { state } => {
            let powered = parse_on_off(&state).ok_or_else(|| {
                format!("Estado inválido '{state}'. Use 'on' ou 'off'.")
            })?;
            manager.set_powered(powered).await?;
            println!(
                "Bluetooth {}.",
                if powered { "ligado" } else { "desligado" }
            );
        }
        Command::Scan { duration } => {
            println!("Escaneando por {duration}s...");
            manager.start_discovery().await?;
            tokio::time::sleep(Duration::from_secs(duration)).await;
            let _ = manager.stop_discovery().await;
            print_snapshot(&manager).await?;
        }
        Command::Watch => watch_events(&manager).await?,
    }

    Ok(())
}

fn parse_on_off(value: &str) -> Option<bool> {
    match value.to_lowercase().as_str() {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    }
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
