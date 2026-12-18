use std::fs;
use std::path::{Path, PathBuf};

const BACKLIGHT_DIR: &str = "/sys/class/backlight";

#[derive(Debug, Clone)]
pub struct BrightnessInfo {
    pub device: String,
    pub current: u32,
    pub max: u32,
}

impl BrightnessInfo {
    pub fn percent(&self) -> u8 {
        if self.max == 0 {
            return 0;
        }
        ((self.current as f64 / self.max as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }

    pub fn value_for_percent(&self, percent: u8) -> u32 {
        let pct = (percent.min(100) as f64) / 100.0;
        (pct * self.max as f64).round().clamp(0.0, self.max as f64) as u32
    }
}

pub fn detect_device(preferred: Option<&str>) -> Option<(String, PathBuf)> {
    let base = Path::new(BACKLIGHT_DIR);
    if let Some(name) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        let path = base.join(name);
        if path.is_dir() {
            return Some((name.to_string(), path));
        }
    }

    let entries = fs::read_dir(base).ok()?;
    let mut candidates: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path = entry.path();
            if path.join("brightness").is_file() && path.join("max_brightness").is_file() {
                Some((name, path))
            } else {
                None
            }
        })
        .collect();

    // Prefere backlight nativo/intel/amd antes de dispositivos genéricos
    candidates.sort_by(|a, b| {
        let score = |name: &str| {
            if name.contains("intel") || name.contains("amdgpu") || name.contains("nvidia") {
                0
            } else if name.contains("acpi_video") {
                2
            } else {
                1
            }
        };
        score(&a.0).cmp(&score(&b.0)).then_with(|| a.0.cmp(&b.0))
    });

    candidates.into_iter().next()
}

pub fn read_brightness(preferred: Option<&str>) -> Option<BrightnessInfo> {
    let (device, path) = detect_device(preferred)?;
    let current = read_u32(&path.join("brightness"))?;
    let max = read_u32(&path.join("max_brightness"))?;
    if max == 0 {
        return None;
    }
    Some(BrightnessInfo {
        device,
        current: current.min(max),
        max,
    })
}

pub async fn set_brightness_raw(
    connection: &zbus::Connection,
    device: &str,
    value: u32,
) -> Result<(), String> {
    let proxy = zbus::Proxy::new(
        connection,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    )
    .await
    .map_err(|e| format!("Falha ao conectar ao logind: {e}"))?;

    proxy
        .call_method("SetBrightness", &("backlight", device, value))
        .await
        .map_err(|e| format!("Falha ao ajustar brilho via logind: {e}"))?;

    Ok(())
}

pub async fn set_brightness_percent(
    connection: &zbus::Connection,
    preferred: Option<&str>,
    percent: u8,
) -> Result<BrightnessInfo, String> {
    let info = read_brightness(preferred)
        .ok_or_else(|| "Nenhum dispositivo de brilho encontrado".to_string())?;
    let target = info.value_for_percent(percent);
    set_brightness_raw(connection, &info.device, target).await?;
    Ok(BrightnessInfo {
        device: info.device,
        current: target,
        max: info.max,
    })
}

fn read_u32(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse::<u32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_conversion_roundtrips_cleanly() {
        let info = BrightnessInfo {
            device: "intel_backlight".to_string(),
            current: 13333,
            max: 26666,
        };
        assert_eq!(info.percent(), 50);
        assert_eq!(info.value_for_percent(100), 26666);
        assert_eq!(info.value_for_percent(0), 0);
        assert_eq!(info.value_for_percent(50), 13333);
    }
}
