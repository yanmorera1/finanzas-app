use crate::{invalid, Result};
use rusqlite::{
    hooks::{AuthAction, AuthContext, Authorization},
    params, Connection, OpenFlags, OptionalExtension,
};
use std::path::Path;

/// Las migraciones anteriores ya no corrigen datos de esas versiones: solo sirven para crear una base nueva.
const OLDEST: usize = 9;

/// Cada entrada sube la versión en uno. Solo se agregan al final.
const MIGRATIONS: [&str; 11] = [
    include_str!("schema.sql"),
    SEED,
    include_str!("pagos.sql"),
    include_str!("asignado.sql"),
    include_str!("comprobantes.sql"),
    include_str!("dolares.sql"),
    include_str!("saldo.sql"),
    include_str!("cajitas.sql"),
    include_str!("seguros.sql"),
    include_str!("reforma.sql"),
    include_str!("proyectos.sql"),
];

const SEED: &str = "
INSERT INTO accounts (name, type) VALUES ('Efectivo','cash'), ('Cuenta de ahorros','savings');
INSERT INTO categories (name, kind, fixed, sort) VALUES
  ('Comida','expense',0,1), ('Arriendo','expense',1,2), ('Servicios','expense',1,3),
  ('Suscripciones','expense',1,4), ('Créditos','debt',1,5), ('Cuota apartamento','goal',1,6),
  ('Selfcare','expense',0,7), ('Compras','expense',0,8), ('Otros','expense',0,9),
  ('Salario','income',0,10), ('Prima','income',0,11), ('Otros ingresos','income',0,12);
INSERT INTO conditions (name, metric, op, value, action) VALUES
  ('Presupuesto casi agotado','category_pct','>=',80,'notify'),
  ('Presupuesto agotado','category_pct','>=',100,'notify');
";

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    prepare(conn)
}

/// Para el servidor de Claude: lee todo, pero solo escribe en el plan, las reglas, los avisos y el historial.
/// No crea ni migra la base; de eso se encarga la app.
pub fn open_restricted(path: &Path) -> Result<Connection> {
    if !path.exists() {
        return invalid("Todavía no hay datos. Abre Finanzas una vez y vuelve a intentar");
    }
    let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    if conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != MIGRATIONS.len() as i64 {
        return invalid("Finanzas se actualizó. Ábrela una vez y reinicia Claude");
    }
    restrict(&mut conn)?;
    Ok(conn)
}

fn restrict(conn: &mut Connection) -> Result<()> {
    const WRITABLE: [&str; 6] = ["plan_items", "plan_values", "rules", "conditions", "condition_fires", "changes"];
    conn.authorizer(Some(|ctx: AuthContext| {
        let allowed = match ctx.action {
            AuthAction::Select | AuthAction::Read { .. } | AuthAction::Function { .. } | AuthAction::Transaction { .. } | AuthAction::Recursive => true,
            AuthAction::Pragma { pragma_value: None, .. } => true,
            // Un gasto nuevo puede necesitar su categoría.
            AuthAction::Insert { table_name } => WRITABLE.contains(&table_name) || table_name == "categories",
            AuthAction::Update { table_name, column_name } => {
                // Al deshacer un concepto nuevo, su pago del calendario queda sin concepto.
                WRITABLE.contains(&table_name) || (table_name, column_name) == ("bills", "plan_item_id")
            }
            AuthAction::Delete { table_name } => WRITABLE.contains(&table_name) || table_name == "plan_assignments",
            _ => false,
        };
        if allowed { Authorization::Allow } else { Authorization::Deny }
    }))?;
    Ok(())
}

pub fn open_in_memory() -> Result<Connection> {
    prepare(Connection::open_in_memory()?)
}

fn prepare(mut conn: Connection) -> Result<Connection> {
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        return invalid("Estos datos son de una versión más nueva de la app. Actualízala para abrirlos");
    }
    if version > 0 && version < OLDEST {
        return invalid("Estos datos son de una versión muy antigua de la app y esta ya no puede actualizarlos");
    }
    for sql in &MIGRATIONS[version..] {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
    if version < 10 {
        crate::tax::reform(&tx, crate::Month::current())?;
    }
    crate::bills::link(&tx)?;
    tx.commit()?;
    Ok(conn)
}

pub fn setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0)).optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}
