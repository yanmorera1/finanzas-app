use crate::{invalid, Error, Result};
use chrono::{Datelike, FixedOffset, Months, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

pub(crate) const MONTH_NAMES: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre",
];

/// Mes calendario, `YYYY-MM`. Guarda el primer día.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Month(NaiveDate);

/// Fecha de hoy en Bogotá, sin importar la zona horaria del equipo.
pub fn today() -> NaiveDate {
    Utc::now().with_timezone(&FixedOffset::west_opt(5 * 3600).unwrap()).date_naive()
}

pub fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").or_else(|_| invalid(format!("La fecha «{s}» no es válida")))
}

impl Month {
    pub fn of(date: NaiveDate) -> Self {
        Month(date.with_day(1).unwrap())
    }
    pub fn current() -> Self {
        Self::of(today())
    }
    pub fn first(self) -> NaiveDate {
        self.0
    }
    pub fn last(self) -> NaiveDate {
        self.plus(1).0.pred_opt().unwrap()
    }
    pub fn plus(self, months: i32) -> Self {
        let n = Months::new(months.unsigned_abs());
        Month(if months >= 0 { self.0 + n } else { self.0 - n })
    }
    /// `enero de 2027`
    pub fn name(self) -> String {
        format!("{} de {}", MONTH_NAMES[self.0.month0() as usize], self.0.year())
    }
    /// Día `day` de este mes, o el último si el mes es más corto.
    pub fn day(self, day: u32) -> NaiveDate {
        self.0.with_day(day).unwrap_or_else(|| self.last())
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m"))
    }
}
impl FromStr for Month {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d")
            .map(Month)
            .or_else(|_| invalid(format!("El mes «{s}» no es válido")))
    }
}
impl TryFrom<String> for Month {
    type Error = Error;
    fn try_from(s: String) -> Result<Self> {
        s.parse()
    }
}
impl From<Month> for String {
    fn from(m: Month) -> String {
        m.to_string()
    }
}
