pub const UPOWER_SERVICE: &str = "org.freedesktop.UPower";
pub const DISPLAY_DEVICE_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub const DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryState {
    Unknown,
    Charging,
    Discharging,
    Empty,
    FullyCharged,
    PendingCharge,
    PendingDischarge,
}

impl From<u32> for BatteryState {
    fn from(value: u32) -> Self {
        match value {
            1 => Self::Charging,
            2 => Self::Discharging,
            3 => Self::Empty,
            4 => Self::FullyCharged,
            5 => Self::PendingCharge,
            6 => Self::PendingDischarge,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub percentage: f64,
    pub state: BatteryState,
    pub energy_rate_watts: f64,
    pub time_to_empty_secs: i64,
    pub time_to_full_secs: i64,
}

impl BatteryInfo {
    pub fn icon_name(&self) -> &'static str {
        let pct = self.percentage.round() as i32;
        let charging = matches!(
            self.state,
            BatteryState::Charging | BatteryState::PendingCharge | BatteryState::FullyCharged
        );

        match (pct, charging) {
            (95..=100, true) => "battery-full-charged-symbolic",
            (90..=100, false) => "battery-full-symbolic",
            (60..=94, true) => "battery-good-charging-symbolic",
            (60..=89, false) => "battery-good-symbolic",
            (25..=59, true) => "battery-low-charging-symbolic",
            (25..=59, false) => "battery-low-symbolic",
            (10..=24, true) => "battery-caution-charging-symbolic",
            (10..=24, false) => "battery-caution-symbolic",
            (_, true) => "battery-empty-charging-symbolic",
            _ => "battery-empty-symbolic",
        }
    }
}

pub async fn read_battery(connection: &zbus::Connection) -> Result<Option<BatteryInfo>, String> {
    let proxy = zbus::Proxy::new(connection, UPOWER_SERVICE, DISPLAY_DEVICE_PATH, DEVICE_IFACE)
        .await
        .map_err(|e| format!("Falha ao conectar ao UPower: {e}"))?;

    let is_present: bool = proxy.get_property("IsPresent").await.unwrap_or(false);
    if !is_present {
        return Ok(None);
    }

    let percentage: f64 = proxy.get_property("Percentage").await.unwrap_or(0.0);
    let state_raw: u32 = proxy.get_property("State").await.unwrap_or(0);
    let energy_rate_watts: f64 = proxy.get_property("EnergyRate").await.unwrap_or(0.0);
    let time_to_empty_secs: i64 = proxy.get_property("TimeToEmpty").await.unwrap_or(0);
    let time_to_full_secs: i64 = proxy.get_property("TimeToFull").await.unwrap_or(0);

    Ok(Some(BatteryInfo {
        percentage: percentage.clamp(0.0, 100.0),
        state: BatteryState::from(state_raw),
        energy_rate_watts,
        time_to_empty_secs,
        time_to_full_secs,
    }))
}

pub fn format_duration(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    let total_mins = (secs + 30) / 60;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 {
        Some(format!("{hours}h {mins:02}min"))
    } else {
        Some(format!("{mins}min"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_duration_handles_hours_and_minutes() {
        assert_eq!(format_duration(0), None);
        assert_eq!(format_duration(-5), None);
        assert_eq!(format_duration(653), Some("11min".to_string()));
        assert_eq!(format_duration(3900), Some("1h 05min".to_string()));
    }
}
