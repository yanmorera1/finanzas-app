//! Registro de esta app como servidor en Claude Desktop.
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::{fs, path::PathBuf};

pub const FLAG: &str = "--mcp";
const NAME: &str = "finanzas";

#[derive(Serialize)]
pub struct State {
    /// Claude Desktop está instalado.
    pub desktop: bool,
    pub connected: bool,
    /// Para agregarlo a Claude Code.
    pub command: String,
}

fn program() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

fn config_path() -> Result<PathBuf, String> {
    Ok(dirs::config_dir().ok_or("No se encontró la carpeta de configuración")?.join("Claude/claude_desktop_config.json"))
}

fn read(path: &PathBuf) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("No se pudo leer la configuración de Claude: {e}")),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(&text).map_err(|_| format!("La configuración de Claude no es un JSON válido y no la toqué: {}", path.display()))
}

fn entry(program: &str) -> Value {
    json!({ "command": program, "args": [FLAG] })
}

pub fn state() -> Result<State, String> {
    let (path, program) = (config_path()?, program()?);
    let connected = read(&path).is_ok_and(|c| c.get("mcpServers").and_then(|s| s.get(NAME)) == Some(&entry(&program)));
    Ok(State {
        desktop: path.parent().is_some_and(|d| d.exists()),
        connected,
        command: format!("claude mcp add --scope user {NAME} -- '{program}' {FLAG}"),
    })
}

/// Agrega el servidor a la configuración de Claude sin tocar lo demás. Antes deja una copia.
pub fn connect() -> Result<(), String> {
    let (path, program) = (config_path()?, program()?);
    let mut config = read(&path)?;
    let servers = config.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err("La configuración de Claude tiene un formato que no reconozco y no la toqué".into());
    };
    servers.insert(NAME.into(), entry(&program));
    let save = || -> std::io::Result<()> {
        if path.exists() {
            fs::copy(&path, path.with_extension("json.antes-de-finanzas"))?;
        }
        let fresh = path.with_extension("json.nuevo");
        fs::write(&fresh, serde_json::to_string_pretty(&config)?)?;
        fs::rename(fresh, &path)
    };
    save().map_err(|e| format!("No se pudo guardar la configuración de Claude: {e}"))
}
