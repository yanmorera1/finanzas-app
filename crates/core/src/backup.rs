use crate::{month::today, Result};
use rusqlite::Connection;
use std::{fs, path::Path};

const KEEP: usize = 14;

/// Guarda la copia de hoy y conserva las de los últimos días. Si la de hoy existe, la actualiza.
pub fn daily(conn: &Connection, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let target = dir.join(format!("finanzas-{}.sqlite", today()));
    // Se escribe aparte y se renombra, para que una copia interrumpida no pase por buena.
    let partial = target.with_extension("parcial");
    let _ = fs::remove_file(&partial);
    conn.backup("main", &partial, None::<fn(rusqlite::backup::Progress)>)?;
    fs::rename(&partial, &target)?;

    let mut copies: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            name.len() == "finanzas-2026-12-23.sqlite".len() && name.starts_with("finanzas-") && name.ends_with(".sqlite")
        })
        .collect();
    copies.sort();
    for old in copies.iter().rev().skip(KEEP) {
        fs::remove_file(old)?;
    }
    Ok(())
}
