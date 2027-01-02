//! Barra de menús, ventanas, avisos y tareas periódicas.
use crate::{mail, Data};
use chrono::{FixedOffset, Timelike, Utc};
use finanzas_core::{backup, bills, classify, conditions, db, money, month::today, summary, wealth, Connection, Month};
use std::{path::PathBuf, time::Duration};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, Rect, Theme,
};
use tauri_plugin_notification::NotificationExt;

const TRAY: &str = "barra";
const EVERY: Duration = Duration::from_secs(5 * 60);
/// El respaldo y un reintento del correo van cada media hora.
const SLOW: u32 = 6;
/// Cada cuánto se mira si Claude cambió algo.
const WATCH: Duration = Duration::from_secs(1);
const NOTICE_HOUR: u32 = 9;

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "abrir", "Abrir Finanzas", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "salir", "Salir", true, None::<&str>)?;
    TrayIconBuilder::with_id(TRAY)
        .icon_templated(Image::from_bytes(include_bytes!("../icons/barra.png"))?)
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "abrir" => show_main(app),
            "salir" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                toggle_panel(tray.app_handle(), rect);
            }
        })
        .build(app)?;

    #[cfg(target_os = "macos")]
    round_panel(app)?;

    let watched = app.clone();
    std::thread::spawn(move || watch(&watched));

    let app = app.clone();
    std::thread::spawn(move || {
        for turn in 0u32.. {
            refresh(&app);
            if turn % SLOW == 0 {
                run_backup(&app);
                daily_mail(&app);
            }
            std::thread::sleep(EVERY);
        }
    });
    Ok(())
}

/// Recorta la ventana del panel con su curva: el vidrio de macOS deja una sombra en las esquinas.
#[cfg(target_os = "macos")]
fn round_panel(app: &AppHandle) -> tauri::Result<()> {
    let Some(panel) = app.get_webview_window("panel") else { return Ok(()) };
    // Tauri corre `setup` en el hilo principal, y la ventana vive lo mismo que la app.
    let window = unsafe { &*panel.ns_window()?.cast::<objc2_app_kit::NSWindow>() };
    if let Some(view) = window.contentView() {
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            layer.setCornerRadius(16.0);
            layer.setMasksToBounds(true);
        }
    }
    Ok(())
}

/// `data_version` solo cambia cuando otro proceso escribe en la base.
fn watch(app: &AppHandle) {
    let version = || {
        let data = app.state::<Data>();
        let conn = data.conn.lock().unwrap();
        conn.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0)).ok()
    };
    let mut seen = version();
    loop {
        std::thread::sleep(WATCH);
        let now = version();
        if now != seen {
            seen = now;
            refresh(app);
        }
    }
}

fn toggle_panel(app: &AppHandle, icon: Rect) {
    let Some(panel) = app.get_webview_window("panel") else { return };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
        return;
    }
    let scale = panel.scale_factor().unwrap_or(1.0);
    let (at, size) = (icon.position.to_physical::<f64>(scale), icon.size.to_physical::<f64>(scale));
    if let Ok(own) = panel.outer_size() {
        let x = at.x + (size.width - own.width as f64) / 2.0;
        let _ = panel.set_position(PhysicalPosition::new(x.max(0.0), at.y + size.height + 4.0 * scale));
    }
    let _ = panel.show();
    let _ = panel.set_focus();
}

pub fn show_main(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    // Sin ventana abierta no ocupa el Dock.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// Después de cada cambio: ventanas, cifra de la barra y avisos nuevos.
pub fn refresh(app: &AppHandle) {
    let _ = wealth::record(&app.state::<Data>().inner().conn.lock().unwrap(), Month::current());
    let _ = app.emit("datos-cambiaron", ());
    let (title, alerts) = {
        let conn = app.state::<Data>().inner().conn.lock().unwrap();
        let month = bills::active_month(&conn, today()).unwrap_or(Month::current());
        let title = summary::month(&conn, month).ok().filter(|s| s.income != 0).map(|s| money::compact_cop(s.available));
        // Antes de que empiece el registro no hay nada que avisar.
        let started = month == Month::current();
        let mut alerts: Vec<_> = if started { conditions::fire(&conn, month).unwrap_or_default() } else { vec![] }
            .into_iter()
            .map(|a| (if a.action == "suggest" { "Sugerencia" } else { "Finanzas" }, a.text))
            .collect();
        if hour() >= NOTICE_HOUR {
            alerts.extend(bills::notice(&conn, today()).ok().flatten().map(|text| ("Pagos", text)));
        }
        if mail_settled(&conn) {
            alerts.extend(classify::reminder(&conn, today()).ok().flatten().map(|text| ("Por clasificar", text)));
        }
        (title, alerts)
    };
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_title(title);
    }
    for (title, text) in alerts {
        notify(app, title, text);
    }
}

fn notify(app: &AppHandle, title: &str, text: String) {
    let _ = app.notification().builder().title(title).body(text).show();
}

fn hour() -> u32 {
    Utc::now().with_timezone(&FixedOffset::west_opt(5 * 3600).unwrap()).hour()
}

pub fn mail_hour(conn: &Connection) -> u32 {
    db::setting(conn, "mail_hour").ok().flatten().and_then(|h| h.parse().ok()).unwrap_or(20)
}

/// Ya llegó la hora del correo y, si está conectado, la revisión de hoy ya corrió o falló.
fn mail_settled(conn: &Connection) -> bool {
    let get = |k| db::setting(conn, k).ok().flatten().unwrap_or_default();
    hour() >= mail_hour(conn) && (get("mail_user").is_empty() || !mail_due(conn) || !get("mail_error").is_empty())
}

fn mail_due(conn: &Connection) -> bool {
    let last = db::setting(conn, "mail_last").ok().flatten().unwrap_or_default();
    hour() >= mail_hour(conn) && last < format!("{}T{:02}", today(), mail_hour(conn))
}

/// El tema elegido en Ajustes. `None`: el del sistema.
pub fn apply_theme(app: &AppHandle) {
    let saved = db::setting(&app.state::<Data>().conn.lock().unwrap(), "theme").ok().flatten();
    app.set_theme(match saved.as_deref() {
        Some("light") => Some(Theme::Light),
        Some("dark") => Some(Theme::Dark),
        _ => None,
    });
}

/// Una revisión al día desde la hora elegida. Si el equipo dormía, corre al despertar.
fn daily_mail(app: &AppHandle) {
    let ready = {
        let data = app.state::<Data>();
        let conn = data.conn.lock().unwrap();
        db::setting(&conn, "mail_user").ok().flatten().is_some_and(|u| !u.is_empty()) && mail_due(&conn)
    };
    if ready {
        match check_mail(app) {
            Ok(mail::Checked { marked, .. }) if !marked.is_empty() => notify(app, "Pagos clasificados", format!("Según tu correo: {}.", marked.join(", "))),
            _ => {}
        }
    }
}

/// Revisa el correo y deja anotado el resultado.
pub fn check_mail(app: &AppHandle) -> Result<mail::Checked, String> {
    let data = app.state::<Data>();
    let result = mail::check(&data);
    {
        let conn = data.conn.lock().unwrap();
        let now = Utc::now().with_timezone(&FixedOffset::west_opt(5 * 3600).unwrap()).format("%Y-%m-%dT%H:%M").to_string();
        let error = result.as_ref().err().cloned().unwrap_or_default();
        if error.is_empty() {
            let _ = db::set_setting(&conn, "mail_last", &now);
        }
        let _ = db::set_setting(&conn, "mail_error", &error);
    }
    refresh(app);
    result
}

pub fn backup_dir(data: &Data) -> PathBuf {
    let chosen = db::setting(&data.conn.lock().unwrap(), "backup_dir").ok().flatten();
    chosen.map(PathBuf::from).unwrap_or_else(|| data.dir.join("respaldos"))
}

pub fn run_backup(app: &AppHandle) {
    let data = app.state::<Data>();
    let dir = backup_dir(&data);
    let result = backup::daily(&data.conn.lock().unwrap(), &dir);
    if let Err(e) = result {
        let _ = app.notification().builder().title("No se pudo hacer el respaldo").body(e.to_string()).show();
    }
}
