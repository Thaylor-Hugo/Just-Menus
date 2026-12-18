use std::collections::HashMap;

use zbus::zvariant::OwnedValue;

pub const SERVICE: &str = "net.hadess.PowerProfiles";
pub const PATH: &str = "/net/hadess/PowerProfiles";
pub const IFACE: &str = "net.hadess.PowerProfiles";

#[derive(Debug, Clone)]
pub struct PowerProfileInfo {
    pub active_profile: String,
    pub available_profiles: Vec<String>,
}

pub async fn read_power_profiles(connection: &zbus::Connection) -> Result<PowerProfileInfo, String> {
    let proxy = zbus::Proxy::new(connection, SERVICE, PATH, IFACE)
        .await
        .map_err(|e| format!("Falha ao conectar ao power-profiles-daemon: {e}"))?;

    let active_profile: String = proxy
        .get_property("ActiveProfile")
        .await
        .map_err(|e| format!("Falha ao ler ActiveProfile: {e}"))?;

    let raw_profiles: Vec<HashMap<String, OwnedValue>> =
        proxy.get_property("Profiles").await.unwrap_or_default();

    let mut available_profiles = Vec::new();
    for entry in raw_profiles {
        if let Some(val) = entry.get("Profile")
            && let Ok(name) = <&str>::try_from(val)
        {
            available_profiles.push(name.to_string());
        }
    }

    if available_profiles.is_empty() {
        available_profiles = vec![
            "power-saver".to_string(),
            "balanced".to_string(),
            "performance".to_string(),
        ];
    }

    Ok(PowerProfileInfo {
        active_profile,
        available_profiles,
    })
}

pub async fn set_power_profile(connection: &zbus::Connection, profile: &str) -> Result<(), String> {
    let proxy = zbus::Proxy::new(connection, SERVICE, PATH, IFACE)
        .await
        .map_err(|e| format!("Falha ao conectar ao power-profiles-daemon: {e}"))?;

    proxy
        .set_property("ActiveProfile", profile)
        .await
        .map_err(|e| format!("Falha ao definir perfil '{profile}': {e}"))?;

    Ok(())
}
