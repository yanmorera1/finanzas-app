//! Datos y cálculos de la app. No depende de la interfaz.
pub mod backup;
pub mod banks;
pub mod bills;
pub mod boxes;
pub mod calendar;
pub mod classify;
pub mod conditions;
pub mod db;
pub mod debts;
pub mod goal;
pub mod import;
pub mod money;
pub mod month;
pub mod payslip;
pub mod plan;
mod receipts;
pub mod summary;
mod tax;
pub mod tx;
pub mod wealth;

pub use month::Month;
pub use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("No se pudo leer o guardar en la base de datos: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("No se pudo leer el historial de cambios: {0}")]
    Json(#[from] serde_json::Error),
    #[error("No se pudo usar el archivo: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(msg.into()))
}
