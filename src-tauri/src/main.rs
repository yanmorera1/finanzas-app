#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod claude;
mod commands;
mod mail;
mod shell;
mod trm;

use finanzas_core::{db, Connection};
use std::{path::PathBuf, sync::Mutex};
use tauri::{Manager, WindowEvent};

pub struct Data {
    pub conn: Mutex<Connection>,
    pub dir: PathBuf,
}

/// La carpeta de datos, también sin interfaz. Coincide con `app_data_dir` para el identificador de la app.
fn data_dir() -> Option<PathBuf> {
    std::env::var_os("FINANZAS_DATOS").map(PathBuf::from).or_else(|| Some(dirs::data_dir()?.join("app.finanzas.personal")))
}

fn main() {
    // Claude abre este mismo ejecutable como servidor, sin ventanas.
    if std::env::args().nth(1).as_deref() == Some(claude::FLAG) {
        let dir = data_dir().expect("no hay carpeta de datos");
        if let Err(e) = finanzas_mcp::serve(dir.join("finanzas.sqlite")) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| shell::show_main(app)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--oculta"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            commands::summary,
            commands::month_plan,
            commands::plan_history,
            commands::plan_apply,
            commands::plan_assign,
            commands::plan_undo,
            commands::plan_changes,
            commands::plan_drift,
            commands::tx_list,
            commands::tx_save,
            commands::tx_delete,
            commands::tx_categorize,
            commands::tx_split,
            commands::tx_transfer,
            commands::tx_pending,
            commands::rules,
            commands::rule_delete,
            commands::accounts,
            commands::account_save,
            commands::categories,
            commands::trend,
            commands::agenda,
            commands::calendar,
            commands::savings,
            commands::box_save,
            commands::box_delete,
            commands::boxes_confirm,
            commands::boxes_unconfirm,
            commands::wealth,
            commands::start_month,
            commands::bills,
            commands::bill_save,
            commands::bill_pay,
            commands::bill_unpay,
            commands::mail_state,
            commands::mail_connect,
            commands::mail_disconnect,
            commands::mail_hour,
            commands::banks,
            commands::bank_save,
            commands::bank_delete,
            commands::mail_check,
            commands::mail_dismiss,
            commands::payslip,
            commands::debts,
            commands::debt_update,
            commands::debt_create,
            commands::debt_delete,
            commands::projects,
            commands::project_save,
            commands::project_delete,
            commands::installment_save,
            commands::installment_delete,
            commands::installments_add,
            commands::saving_save,
            commands::saving_delete,
            commands::loose_savings,
            commands::conditions,
            commands::condition_save,
            commands::condition_delete,
            commands::alerts,
            commands::import_preview,
            commands::import_commit,
            commands::settings,
            commands::set_backup_dir,
            commands::set_autostart,
            commands::set_theme,
            commands::claude_state,
            commands::claude_connect,
            commands::open_main,
        ])
        .setup(|app| {
            let dir = data_dir().ok_or("no hay carpeta de datos")?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("finanzas.sqlite"))?;
            app.manage(Data { conn: Mutex::new(conn), dir });
            shell::apply_theme(app.handle());
            shell::setup(app.handle())?;
            if std::env::args().any(|a| a == "--oculta") {
                shell::hide_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // La app sigue en la barra de menús al cerrar la ventana.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == "main" {
                    shell::hide_main(window.app_handle());
                } else {
                    let _ = window.hide();
                }
            }
            WindowEvent::Focused(false) if window.label() == "panel" => {
                let _ = window.hide();
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("no se pudo iniciar la app")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                shell::show_main(_app);
            }
        });
}
