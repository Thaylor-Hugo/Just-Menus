use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy)]
pub struct ConservationInfo {
    pub enabled: bool,
}

pub fn read_conservation(path: &str) -> Option<ConservationInfo> {
    let p = Path::new(path);
    if !p.exists() {
        return None;
    }
    let content = fs::read_to_string(p).ok()?;
    let enabled = content.trim() == "1";
    Some(ConservationInfo { enabled })
}

pub fn set_conservation(
    path: &str,
    on_cmd: &str,
    off_cmd: &str,
    enabled: bool,
) -> Result<(), String> {
    let value = if enabled { "1" } else { "0" };

    // Tenta escrever diretamente no sysfs primeiro (caso haja regra udev)
    if fs::write(path, value).is_ok() {
        return Ok(());
    }

    let cmd_line = if enabled { on_cmd } else { off_cmd }.trim();
    if cmd_line.is_empty() {
        return Err("Sem permissão para alterar o modo de conservação".to_string());
    }

    let mut parts = cmd_line.split_whitespace();
    let program = parts
        .next()
        .ok_or_else(|| "Comando de modo de conservação vazio".to_string())?;
    let args: Vec<&str> = parts.collect();

    let output = Command::new(program)
        .args(&args)
        .output()
        .map_err(|e| format!("Falha ao executar '{program}': {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            Err(format!("Falha ao alterar modo conservação (código {:?})", output.status.code()))
        } else {
            Err(stderr)
        }
    }
}
