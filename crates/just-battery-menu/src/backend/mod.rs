pub mod backlight;
pub mod battery;
pub mod conservation;
pub mod power;

use crate::config::AppConfig;

#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub battery: Option<battery::BatteryInfo>,
    pub brightness: Option<backlight::BrightnessInfo>,
    pub power: Option<power::PowerProfileInfo>,
    pub conservation: Option<conservation::ConservationInfo>,
}

pub async fn connect_system() -> Result<zbus::Connection, zbus::Error> {
    zbus::Connection::system().await
}

pub async fn collect_snapshot(
    connection: &zbus::Connection,
    config: &AppConfig,
) -> SystemSnapshot {
    let battery = battery::read_battery(connection).await.ok().flatten();
    let brightness = backlight::read_brightness(if config.backlight_device.is_empty() {
        None
    } else {
        Some(config.backlight_device.as_str())
    });
    let power = power::read_power_profiles(connection).await.ok();
    let conservation = conservation::read_conservation(&config.conservation_path);

    SystemSnapshot {
        battery,
        brightness,
        power,
        conservation,
    }
}
