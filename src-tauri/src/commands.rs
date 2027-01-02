use crate::{claude, mail, shell, Data};
use finanzas_core::{banks, bills, boxes, calendar, classify, conditions, month::{parse_date, today}, db, debts, goal, import, payslip, plan, summary, tx, wealth, Connection, Month, Result as CoreResult};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

type Res<T> = Result<T, String>;
type Db<'a> = State<'a, Data>;

fn read<T>(db: Db, f: impl FnOnce(&Connection) -> CoreResult<T>) -> Res<T> {
    f(&db.conn.lock().unwrap()).map_err(|e| e.to_string())
}

fn write<T>(app: &AppHandle, db: Db, f: impl FnOnce(&mut Connection) -> CoreResult<T>) -> Res<T> {
    let out = f(&mut db.conn.lock().unwrap()).map_err(|e| e.to_string())?;
    shell::refresh(app);
    Ok(out)
}

#[tauri::command]
pub fn summary(db: Db, month: Month) -> Res<summary::Summary> {
    read(db, |c| summary::month(c, month))
}
#[tauri::command]
pub fn month_plan(db: Db, month: Month) -> Res<plan::MonthPlan> {
    read(db, |c| plan::month_plan(c, month))
}
#[tauri::command]
pub fn plan_history(db: Db, item_id: i64) -> Res<Vec<plan::PlanValue>> {
    read(db, |c| plan::history(c, item_id))
}
#[tauri::command]
pub fn plan_apply(app: AppHandle, db: Db, changes: Vec<plan::PlanChange>) -> Res<plan::Change> {
    write(&app, db, |c| plan::apply(c, &changes, "app"))
}
#[tauri::command]
pub fn plan_assign(app: AppHandle, db: Db, month: Month, items: Vec<i64>, on: bool) -> Res<()> {
    write(&app, db, |c| plan::assign(c, month, &items, on))
}
#[tauri::command]
pub fn plan_undo(app: AppHandle, db: Db, id: String) -> Res<plan::Change> {
    write(&app, db, |c| plan::undo(c, &id))
}
#[tauri::command]
pub fn plan_changes(db: Db) -> Res<Vec<plan::Change>> {
    read(db, plan::changes)
}
#[tauri::command]
pub fn plan_drift(db: Db, month: Month) -> Res<Vec<plan::Drift>> {
    read(db, |c| plan::drift(c, month))
}

#[tauri::command]
pub fn tx_list(db: Db, filter: tx::Filter) -> Res<Vec<tx::Tx>> {
    read(db, |c| tx::list(c, &filter))
}
#[tauri::command]
pub fn tx_save(app: AppHandle, db: Db, id: Option<i64>, input: tx::TxInput) -> Res<()> {
    write(&app, db, |c| match id {
        Some(id) => tx::update(c, id, &input),
        None => tx::add(c, &input).map(|_| ()),
    })
}
#[tauri::command]
pub fn tx_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| tx::delete(c, id))
}
#[tauri::command]
pub fn tx_categorize(app: AppHandle, db: Db, id: i64, category_id: i64, remember: bool) -> Res<()> {
    write(&app, db, |c| classify::classify(c, id, category_id, remember))
}
#[tauri::command]
pub fn tx_split(app: AppHandle, db: Db, id: i64, parts: Vec<classify::Part>) -> Res<()> {
    write(&app, db, |c| classify::split(c, id, &parts))
}
#[tauri::command]
pub fn tx_transfer(app: AppHandle, db: Db, id: i64, account_id: i64) -> Res<()> {
    write(&app, db, |c| classify::transfer(c, id, account_id))
}
#[tauri::command]
pub fn tx_pending(db: Db) -> Res<Vec<classify::Pending>> {
    read(db, classify::pending)
}
#[tauri::command]
pub fn rules(db: Db) -> Res<Vec<classify::Rule>> {
    read(db, classify::rules)
}
#[tauri::command]
pub fn rule_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| classify::forget(c, id))
}
#[tauri::command]
pub fn accounts(db: Db) -> Res<Vec<tx::Account>> {
    read(db, tx::accounts)
}
#[tauri::command]
pub fn account_save(app: AppHandle, db: Db, id: Option<i64>, name: String, kind: String) -> Res<()> {
    write(&app, db, |c| tx::save_account(c, id, &name, &kind))
}
#[tauri::command]
pub fn categories(db: Db) -> Res<Vec<tx::Category>> {
    read(db, tx::categories)
}

#[tauri::command]
pub fn trend(db: Db, to: Month) -> Res<Vec<summary::MonthTotal>> {
    read(db, |c| summary::trend(c, to))
}

#[derive(Serialize)]
pub struct Agenda {
    month: Vec<bills::Due>,
    /// Lo pendiente hasta el mes siguiente, por fecha.
    next: Vec<bills::Due>,
}
#[tauri::command]
pub fn agenda(db: Db, month: Month) -> Res<Agenda> {
    read(db, |c| {
        let now = today();
        Ok(Agenda { month: bills::agenda(c, month, month, now)?, next: bills::unpaid(c, month.plus(1), now)? })
    })
}
#[tauri::command]
pub fn calendar(db: Db, month: Month) -> Res<calendar::Calendar> {
    read(db, |c| calendar::month(c, month, today()))
}
#[tauri::command]
pub fn savings(db: Db, date: String) -> Res<boxes::Savings> {
    read(db, |c| boxes::savings(c, parse_date(&date)?))
}
#[tauri::command]
pub fn box_save(app: AppHandle, db: Db, input: boxes::BoxInput) -> Res<()> {
    write(&app, db, |c| boxes::save(c, &input, today()))
}
#[tauri::command]
pub fn box_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| boxes::delete(c, id))
}
#[tauri::command]
pub fn boxes_confirm(app: AppHandle, db: Db, date: String, real: Vec<boxes::Real>) -> Res<()> {
    write(&app, db, |c| boxes::confirm(c, &date, &real, today()))
}
#[tauri::command]
pub fn boxes_unconfirm(app: AppHandle, db: Db, date: String) -> Res<()> {
    write(&app, db, |c| boxes::unconfirm(c, &date))
}
#[tauri::command]
pub fn wealth(db: Db) -> Res<Vec<wealth::Wealth>> {
    read(db, wealth::history)
}
#[tauri::command]
pub fn start_month(db: Db) -> Res<Month> {
    read(db, bills::start_month)
}
#[tauri::command]
pub fn bills(db: Db) -> Res<Vec<bills::Bill>> {
    read(db, bills::list)
}
#[tauri::command]
pub fn bill_save(app: AppHandle, db: Db, bill: bills::Bill) -> Res<()> {
    write(&app, db, |c| if bill.id == 0 { bills::create(c, &bill) } else { bills::update(c, &bill) })
}
#[tauri::command]
pub fn bill_pay(app: AppHandle, db: Db, id: i64, period: Month, date: String, amount: Option<i64>, account_id: Option<i64>) -> Res<()> {
    write(&app, db, |c| bills::pay(c, id, period, &date, amount, account_id))
}
#[tauri::command]
pub fn bill_unpay(app: AppHandle, db: Db, id: i64, period: Month) -> Res<()> {
    write(&app, db, |c| bills::unpay(c, id, period))
}

#[derive(Serialize)]
pub struct MailState {
    user: Option<String>,
    hour: u32,
    last: Option<String>,
    error: Option<String>,
    unread: Vec<bills::Unread>,
}
#[tauri::command]
pub fn mail_state(db: Db) -> Res<MailState> {
    read(db, |c| {
        let get = |k| Ok::<_, finanzas_core::Error>(db::setting(c, k)?.filter(|v| !v.is_empty()));
        Ok(MailState { user: get("mail_user")?, hour: shell::mail_hour(c), last: get("mail_last")?, error: get("mail_error")?, unread: bills::unread(c)? })
    })
}
#[tauri::command(async)]
pub fn mail_connect(app: AppHandle, db: Db, user: String, password: String) -> Res<()> {
    mail::connect(&db, user.trim(), &password)?;
    shell::refresh(&app);
    Ok(())
}
#[tauri::command]
pub fn mail_disconnect(app: AppHandle, db: Db) -> Res<()> {
    mail::disconnect(&db)?;
    shell::refresh(&app);
    Ok(())
}
#[tauri::command]
pub fn mail_hour(app: AppHandle, db: Db, hour: u32) -> Res<()> {
    write(&app, db, |c| db::set_setting(c, "mail_hour", &hour.min(23).to_string()))
}
#[tauri::command]
pub fn banks(db: Db) -> Res<Vec<banks::Bank>> {
    read(db, banks::list)
}
#[tauri::command]
pub fn bank_save(app: AppHandle, db: Db, bank: banks::Bank) -> Res<()> {
    write(&app, db, |c| banks::save(c, &bank))
}
#[tauri::command]
pub fn bank_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| banks::delete(c, id))
}
#[tauri::command(async)]
pub fn mail_check(app: AppHandle) -> Res<mail::Checked> {
    shell::check_mail(&app)
}

#[tauri::command]
pub fn mail_dismiss(app: AppHandle, db: Db, id: String) -> Res<()> {
    write(&app, db, |c| bills::dismiss(c, &id))
}
#[tauri::command]
pub fn payslip(db: Db, month: Month) -> Res<Option<payslip::View>> {
    read(db, |c| payslip::for_month(c, month))
}

#[tauri::command]
pub fn debts(db: Db) -> Res<Vec<debts::Debt>> {
    read(db, debts::list)
}
#[tauri::command]
pub fn debt_update(app: AppHandle, db: Db, edit: debts::DebtEdit) -> Res<()> {
    write(&app, db, |c| debts::update(c, &edit))
}

#[tauri::command]
pub fn debt_create(app: AppHandle, db: Db, debt: debts::NewDebt) -> Res<i64> {
    write(&app, db, |c| debts::create(c, &debt))
}

#[tauri::command]
pub fn debt_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| debts::delete(c, id))
}

#[tauri::command]
pub fn projects(db: Db) -> Res<Vec<goal::Progress>> {
    read(db, goal::list)
}
#[tauri::command]
pub fn project_save(app: AppHandle, db: Db, project: goal::ProjectInput) -> Res<i64> {
    write(&app, db, |c| goal::save(c, &project))
}
#[tauri::command]
pub fn project_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| goal::delete(c, id))
}
#[tauri::command]
pub fn installment_save(app: AppHandle, db: Db, project: i64, installment: goal::InstallmentInput) -> Res<()> {
    write(&app, db, |c| goal::save_installment(c, project, &installment))
}
#[tauri::command]
pub fn installment_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| goal::delete_installment(c, id))
}
#[tauri::command]
pub fn installments_add(app: AppHandle, db: Db, project: i64, series: goal::Series) -> Res<()> {
    write(&app, db, |c| goal::add_series(c, project, &series))
}
#[tauri::command]
pub fn saving_save(app: AppHandle, db: Db, saving: goal::Saving) -> Res<()> {
    write(&app, db, |c| goal::save_saving(c, &saving))
}
#[tauri::command]
pub fn saving_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| goal::delete_saving(c, id))
}
#[tauri::command]
pub fn loose_savings(db: Db) -> Res<Vec<goal::Saving>> {
    read(db, |c| Ok(goal::savings(c)?.into_iter().filter(|s| s.goal_id.is_none()).collect()))
}

#[tauri::command]
pub fn conditions(db: Db) -> Res<Vec<conditions::Condition>> {
    read(db, conditions::list)
}
#[tauri::command]
pub fn condition_save(app: AppHandle, db: Db, condition: conditions::Condition) -> Res<()> {
    write(&app, db, |c| conditions::save(c, &condition))
}
#[tauri::command]
pub fn condition_delete(app: AppHandle, db: Db, id: i64) -> Res<()> {
    write(&app, db, |c| conditions::delete(c, id))
}
#[tauri::command]
pub fn alerts(db: Db, month: Month) -> Res<Vec<conditions::Alert>> {
    read(db, |c| conditions::active(c, month))
}

#[tauri::command]
pub fn import_preview(db: Db, files: Vec<import::File>) -> Res<import::Preview> {
    read(db, |c| import::preview(c, &files))
}
#[tauri::command]
pub fn import_commit(app: AppHandle, db: Db, preview: import::Preview) -> Res<()> {
    write(&app, db, |c| import::commit(c, &preview))
}

#[derive(Serialize)]
pub struct Settings {
    data_dir: String,
    backup_dir: String,
    autostart: bool,
    theme: String,
}
#[tauri::command]
pub fn settings(app: AppHandle, db: Db) -> Res<Settings> {
    Ok(Settings {
        data_dir: db.dir.display().to_string(),
        backup_dir: shell::backup_dir(&db).display().to_string(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        theme: read(db, |c| db::setting(c, "theme"))?.unwrap_or_else(|| "system".into()),
    })
}
#[tauri::command]
pub fn set_backup_dir(app: AppHandle, db: Db, dir: String) -> Res<()> {
    read(db, |c| db::set_setting(c, "backup_dir", &dir))?;
    shell::run_backup(&app);
    Ok(())
}
#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Res<()> {
    let auto = app.autolaunch();
    if enabled { auto.enable() } else { auto.disable() }.map_err(|e| e.to_string())
}
#[tauri::command]
pub fn set_theme(app: AppHandle, db: Db, theme: String) -> Res<()> {
    read(db, |c| db::set_setting(c, "theme", &theme))?;
    shell::apply_theme(&app);
    Ok(())
}
#[tauri::command]
pub fn open_main(app: AppHandle) {
    shell::show_main(&app);
}

#[tauri::command]
pub fn claude_state() -> Res<claude::State> {
    claude::state()
}
#[tauri::command]
pub fn claude_connect() -> Res<()> {
    claude::connect()
}
