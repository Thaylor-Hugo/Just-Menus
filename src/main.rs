mod dbus;

use std::collections::HashMap;

use tracing_subscriber::EnvFilter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

fn prop_str<'a>(props: &'a HashMap<String, OwnedValue>, key: &str) -> &'a str {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<&str>().ok())
        .unwrap_or("?")
}

fn prop_bool(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<bool>().ok())
        .unwrap_or(false)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let conn = dbus::connect_system().await?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    )
    .await?;

    let objects: ManagedObjects = proxy.call("GetManagedObjects", &()).await?;

    for (path, interfaces) in &objects {
        if let Some(adapter) = interfaces.get("org.bluez.Adapter1") {
            let alias = prop_str(adapter, "Alias");
            let powered = prop_bool(adapter, "Powered");
            println!("Adaptador: {path} (Alias: {alias}, Powered: {powered})");
        }
        if let Some(device) = interfaces.get("org.bluez.Device1") {
            let alias = prop_str(device, "Alias");
            let paired = prop_bool(device, "Paired");
            let connected = prop_bool(device, "Connected");
            println!(
                "Dispositivo: {path} (Alias: {alias}, Paired: {paired}, Connected: {connected})"
            );
        }
    }

    Ok(())
}
