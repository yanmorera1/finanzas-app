//! Plantillas de los correos de cada banco: qué movimiento demuestra un aviso, o por qué no es uno.
use crate::{bills::Email, money::parse_cop};

pub(crate) const NU: &str = "nu@nu.com.co";

/// Así se llaman en la tabla de bancos, y así empieza el nombre de su cuenta en la app.
const NU_CARD: &str = "Nu";
const RAPPI: &str = "Rappi";
const DAVIVIENDA: &str = "Davivienda";

/// El texto de una tarjeta es el nombre de su banco.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    /// Salió de la cuenta y puede llegar otro aviso del mismo pago desde el banco que lo recibe.
    Payment,
    Transfer,
    Purchase(String),
    CardPayment(String),
    /// Plata prestada: sube la deuda, no es un gasto.
    Advance(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Receipt {
    pub kind: Kind,
    pub amount: i64,
    pub merchant: Option<String>,
    /// Con qué lo nombra la app si el correo no dice a quién.
    pub what: String,
    /// Emisor, tipo y número: el mismo número es el mismo movimiento.
    pub key: Option<(&'static str, &'static str, String)>,
}

impl Receipt {
    /// El nombre con el que otro banco avisa este mismo pago. `None` si solo lo avisa uno.
    pub fn counterpart(&self) -> Option<&str> {
        match &self.kind {
            Kind::Payment => self.merchant.as_deref(),
            // PSE y Nu nombran al banco que recauda, no a la tarjeta.
            Kind::CardPayment(card) if [RAPPI, DAVIVIENDA].contains(&card.as_str()) => Some("Davivienda"),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Reading {
    Movement(Receipt),
    /// Rechazos, dinero que entra, extractos y publicidad.
    Skip,
    /// Habla de un movimiento, pero ninguna plantilla lo lee.
    Unknown,
}

/// Por el asunto se sabe que no vale la pena bajarlo; los extractos además pesan.
pub(crate) fn dull(e: &Email) -> bool {
    let subject = plain(&e.subject);
    ["extracto", "certificado", "faltan fondos", "rechazad", "pre-aprobad", "preaprobad"].iter().any(|w| subject.contains(w))
}

pub(crate) fn read(e: &Email, body: &str, bank: &str) -> Reading {
    let t = Text::new(body);
    let subject = plain(&e.subject);
    if dull(e) {
        return Reading::Skip;
    }
    let found = match e.from.to_lowercase().as_str() {
        NU => nu(e, &subject, body, &t),
        "serviciopse@achcolombia.com.co" => pse(&subject, &t),
        "noreply@rappicard.co" => rappi_card(&subject, &t),
        "noreply@rappipay.co" => rappi_account(&subject, &t),
        "notificaciones@lulobank.com" => lulo(&subject, &t),
        "banco_davivienda@davivienda.com" => davivienda(&t),
        "pagosenlinea@davivienda.com" => davivienda_online(&subject, &t),
        _ => sentence(&t, bank),
    };
    match found {
        Some(Reading::Movement(r)) if r.amount <= 0 => Reading::Unknown,
        Some(r) => r,
        None if looks_like_a_movement(&t) => Reading::Unknown,
        None => Reading::Skip,
    }
}

fn looks_like_a_movement(t: &Text) -> bool {
    let has = |words: &[&str]| words.iter().any(|w| t.folded.contains(w));
    t.folded.contains('$')
        && has(&["realizaste", "hiciste", "pagaste", "compraste", "retiraste", "transferiste", "se ha registrado", "fue enviada", "ha sido exitos"])
        && !has(&["rechaz", "declinad", "no pudimos", "preaprob", "pre-aprob", "recibiste"])
}

/// Un monto ilegible queda en cero y pasa a «no reconocidos».
fn movement(kind: Kind, amount: Option<i64>, merchant: Option<String>, what: impl Into<String>) -> Option<Reading> {
    keyed(kind, amount, merchant, what, None)
}
fn keyed(
    kind: Kind, amount: Option<i64>, merchant: Option<String>, what: impl Into<String>, key: Option<(&'static str, &'static str, String)>,
) -> Option<Reading> {
    Some(Reading::Movement(Receipt { kind, amount: amount.unwrap_or(0), merchant, what: what.into(), key }))
}

fn nu(e: &Email, subject: &str, body: &str, t: &Text) -> Option<Reading> {
    let amount = first_amount(&t.folded);
    if subject.starts_with("pagaste en ") {
        let name: String = squeeze(&e.subject).chars().skip("pagaste en ".len()).collect();
        // «con Cuenta Nu» va al final; un comercio también puede llevar un «con» en su nombre.
        let (name, with) = match name.rsplit_once(" con ") {
            Some((name, with)) if ["cuenta", "tarjeta", "nu"].iter().any(|w| plain(with).contains(w)) => (name.to_string(), plain(with)),
            _ => (name, String::new()),
        };
        let kind = if with.contains("tarjeta") { Kind::Purchase(NU_CARD.into()) } else { Kind::Payment };
        return movement(kind, amount, Some(name.trim_end_matches('.').to_string()), "Pago desde Nu");
    }
    if subject.starts_with("tu dinero ya va en camino") {
        return movement(Kind::Transfer, amount, after(body, "recibe"), "Transferencia desde Nu");
    }
    if subject.contains("comprobante de pago de servicio") {
        return movement(Kind::Payment, amount, after(body, "se realizara el pago"), "Pago de servicio desde Nu");
    }
    if subject.contains("ya entro tu pago") && t.folded.contains("tarjeta de credito") {
        return movement(Kind::CardPayment(NU_CARD.into()), t.amount("tu pago fue de"), None, "Pago de la tarjeta Nu");
    }
    None
}

fn pse(subject: &str, t: &Text) -> Option<Reading> {
    if !subject.contains("transaccion aprobada") {
        return Some(Reading::Skip);
    }
    let company = t.between("empresa:", &["descripcion:", "fecha de la transaccion"]);
    keyed(Kind::Payment, t.amount("valor:"), company, "Pago por PSE", cus(t).or_else(|| cus(&Text::new(subject))))
}

fn cus(t: &Text) -> Option<(&'static str, &'static str, String)> {
    Some(("ach", "cus", t.digits("cus")?))
}

fn rappi_card(subject: &str, t: &Text) -> Option<Reading> {
    if subject.contains("comprobante de pago") && t.folded.contains("recibimos el pago de tu tarjeta") {
        return movement(Kind::CardPayment(RAPPI.into()), t.amount("monto"), None, "Pago de la tarjeta Rappi");
    }
    if t.folded.contains("realizaste una compra") {
        let shop = t.between("comercio", &["fecha de la transaccion", "no. de autorizacion", "metodo de pago", "¿necesitas"]);
        return movement(Kind::Purchase(RAPPI.into()), t.amount("monto"), shop, "Compra con la tarjeta Rappi");
    }
    if subject.contains("avance") {
        return movement(Kind::Advance(RAPPI.into()), t.amount("monto solicitado"), None, "Avance de la tarjeta Rappi");
    }
    None
}

fn rappi_account(subject: &str, t: &Text) -> Option<Reading> {
    if subject.contains("ya esta disponible") {
        return Some(Reading::Skip);
    }
    if !t.folded.contains("transferencia fue enviada con exito") {
        return None;
    }
    let bank = t.between("banco", &["costo de la", "nro. de", "descripcion", "fecha de"]);
    let what = format!("Transferencia desde RappiCuenta{}", bank.map(|b| format!(" a {b}")).unwrap_or_default());
    movement(Kind::Transfer, t.amount("monto transferido"), None, what)
}

fn lulo(subject: &str, t: &Text) -> Option<Reading> {
    if subject != "pago hecho" || !t.folded.contains("el pago de tu credito") {
        return None;
    }
    keyed(Kind::Payment, first_amount(&t.folded), Some("LULO BANK".into()), "Pago del crédito Lulo", cus(t))
}

fn davivienda(t: &Text) -> Option<Reading> {
    let class = plain(&t.between("clase de movimiento:", &["respuesta:", "lugar de transaccion", "atentamente"])?);
    if t.folded.contains("respuesta:") && !t.folded.contains("respuesta: aprobad") {
        return Some(Reading::Skip);
    }
    // El lugar llega en ceros cuando no hay comercio.
    let place = t.between("lugar de transaccion:", &["atentamente"]).filter(|p| p.chars().any(char::is_alphabetic));
    let amount = t.amount("valor transaccion:");
    if t.folded.contains("tarjeta credito terminada") {
        return match () {
            _ if class.starts_with("compra") => movement(Kind::Purchase(DAVIVIENDA.into()), amount, place, "Compra con la tarjeta Davivienda"),
            _ if class.starts_with("avance") => movement(Kind::Advance(DAVIVIENDA.into()), amount, None, "Avance de la tarjeta Davivienda"),
            _ => Some(Reading::Unknown),
        };
    }
    if ["abono", "consignacion", "deposito", "credito"].iter().any(|w| class.starts_with(w)) {
        return Some(Reading::Skip);
    }
    movement(Kind::Transfer, amount, place, format!("{} en Davivienda", t.between("clase de movimiento:", &["respuesta:", "lugar de transaccion"])?))
}

fn davivienda_online(subject: &str, t: &Text) -> Option<Reading> {
    if subject != "pago exitoso" {
        return None;
    }
    let concept = t.between("concepto:", &["valor total"]);
    let amount = t.amount("valor total:");
    if concept.as_deref().is_some_and(|c| plain(c).contains("tarjeta")) {
        return movement(Kind::CardPayment(DAVIVIENDA.into()), amount, None, "Pago de la tarjeta Davivienda");
    }
    movement(Kind::Payment, amount, Some("Davivienda".into()), "Pago a Davivienda")
}

/// Cualquier otro banco: la frase que dice qué pasó, como «Compraste $45.900 en TIENDA con tu T.Deb *1234».
fn sentence(t: &Text, bank: &str) -> Option<Reading> {
    const VERBS: [(&str, Verb); 20] = [
        ("compraste", Verb::Buy), ("compra por", Verb::Buy), ("realizaste una compra", Verb::Buy), ("hiciste una compra", Verb::Buy),
        ("compra aprobada", Verb::Buy),
        ("pagaste", Verb::Pay), ("pago por", Verb::Pay), ("realizaste un pago", Verb::Pay), ("hiciste un pago", Verb::Pay),
        ("recarga de", Verb::Pay), ("recargaste", Verb::Pay),
        ("transferiste", Verb::Send), ("enviaste", Verb::Send), ("realizaste una transferencia", Verb::Send), ("hiciste una transferencia", Verb::Send),
        ("retiraste", Verb::Withdraw), ("retiro por", Verb::Withdraw), ("realizaste un retiro", Verb::Withdraw), ("hiciste un retiro", Verb::Withdraw),
        ("avance por", Verb::Advance),
    ];
    if ["rechaz", "declinad", "no fue exitos", "no pudimos", "no se pudo", "solicitud de"].iter().any(|w| t.folded.contains(w)) {
        return Some(Reading::Skip);
    }
    let (at, label, verb) = VERBS.iter().filter_map(|(w, v)| Some((t.folded.find(w)?, *w, *v))).min_by_key(|f| f.0)?;
    if ["recibiste", "te enviaron", "te transfirieron", "te consignaron"].iter().any(|w| t.folded.find(w).is_some_and(|n| n < at)) {
        return Some(Reading::Skip);
    }
    let start = at + label.len();
    let (amount, end) = money(&t.folded, start)?;
    // El monto de una frase queda cerca de su verbo; más lejos es otra cosa, como un cupo o una promoción.
    if t.folded[start..end].chars().count() > 90 {
        return None;
    }
    let near: String = t.folded[at..].chars().take(260).collect();
    let credit = ["t.cred", "tarjeta de credito", "tarjeta credito", "tc *"].iter().any(|w| near.contains(w));
    let own_card = near.contains("tu tarjeta de credito") && !near.contains("con tu tarjeta");
    let merchant = match label {
        // «Recarga de Tarjeta Cívica por $10.000»
        "recarga de" => t.between(label, &[" por $", " por cop"]),
        _ => t.party(end),
    };
    let (kind, what) = match verb {
        Verb::Advance => (Kind::Advance(bank.into()), "Avance de la tarjeta"),
        Verb::Pay if own_card => (Kind::CardPayment(bank.into()), "Pago de la tarjeta"),
        Verb::Buy | Verb::Pay if credit => (Kind::Purchase(bank.into()), "Compra con la tarjeta"),
        Verb::Buy | Verb::Pay => (Kind::Payment, "Pago desde"),
        Verb::Send => (Kind::Transfer, "Transferencia desde"),
        Verb::Withdraw => (Kind::Transfer, "Retiro en"),
    };
    let merchant = if matches!(kind, Kind::CardPayment(_) | Kind::Advance(_)) || matches!(verb, Verb::Withdraw) { None } else { merchant };
    movement(kind, Some(amount), merchant, format!("{what} {bank}"))
}

#[derive(Debug, Clone, Copy)]
enum Verb {
    Buy,
    Pay,
    Send,
    Withdraw,
    Advance,
}

/// El primer monto con `$` o `COP` desde una posición, y dónde termina.
fn money(folded: &str, from: usize) -> Option<(i64, usize)> {
    let mut at = from;
    loop {
        let (n, mark) = ["$", "cop"].iter().filter_map(|m| Some((folded[at..].find(m)?, *m))).min_by_key(|f| f.0)?;
        let after = at + n + mark.len();
        let rest = &folded[after..];
        let skip = rest.len() - rest.trim_start_matches([' ', '$']).len();
        let digits = &rest[skip..];
        let len = digits.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(digits.len());
        let number = digits[..len].trim_end_matches(['.', ',']);
        if let Some(amount) = parse_cop(number).filter(|a| *a > 0) {
            return Some((amount, after + skip + number.len()));
        }
        at = after;
    }
}

/// El cuerpo en una sola línea: las tablas de cada correo parten las etiquetas y los valores de forma distinta.
struct Text {
    original: String,
    folded: String,
}

impl Text {
    fn new(body: &str) -> Self {
        let original = squeeze(&body.replace('|', " "));
        Text { folded: fold(&original), original }
    }

    /// Lo que está entre una etiqueta y la más cercana de las que la siguen.
    fn between(&self, label: &str, ends: &[&str]) -> Option<String> {
        let start = self.folded.find(label)? + label.len();
        let rest = &self.folded[start..];
        let end = ends.iter().filter_map(|e| rest.find(e)).min()?;
        let skip = self.folded[..start].chars().count();
        let text: String = self.original.chars().skip(skip).take(rest[..end].chars().count().min(60)).collect();
        let text = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '-' | '.' | ',' | '_')).to_string();
        (!text.is_empty()).then_some(text)
    }

    /// A quién se le pagó, según lo que sigue al monto. `None` si solo dice un número de cuenta.
    fn party(&self, from: usize) -> Option<String> {
        const STOPS: [&str; 13] = [
            " con tu ", " desde ", ", el ", " a las ", " por codigo", " si tienes", ". ", " el 0", " el 1", " el 2", " el 3", " con cargo", " con la ",
        ];
        let window: usize = self.folded[from..].chars().take(200).map(char::len_utf8).sum();
        let near = &self.folded[from..from + window];
        let mut at = 0;
        // La primera «en» o «a» puede llevar a una llave o a una cuenta; el nombre viene después.
        while let Some((n, word)) = [" en ", " a "].iter().filter_map(|w| Some((near[at..].find(w)?, *w))).min_by_key(|f| f.0) {
            let start = at + n + word.len();
            let rest = &near[start..];
            let end = STOPS.iter().filter_map(|s| rest.find(s)).min().unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches(['.', ',', ' ']);
            let number = ["la llave", "la cuenta", "cuenta", "las "].iter().any(|w| rest.starts_with(w)) || !name.chars().any(char::is_alphabetic);
            if !number {
                let skip = self.folded[..from + start].chars().count();
                return Some(self.original.chars().skip(skip).take(name.chars().count().min(60)).collect::<String>().trim().to_string());
            }
            at = start;
        }
        None
    }

    /// El primer número después de una etiqueta, si está pegado a ella.
    fn number(&self, label: &str) -> Option<&str> {
        let rest = &self.folded[self.folded.find(label)? + label.len()..];
        let at = rest.find(|c: char| c.is_ascii_digit())?;
        if rest[..at].chars().any(char::is_alphabetic) {
            return None;
        }
        let rest = &rest[at..];
        Some(rest[..rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(rest.len())].trim_end_matches(['.', ',']))
    }
    fn amount(&self, label: &str) -> Option<i64> {
        parse_cop(self.number(label)?)
    }
    fn digits(&self, label: &str) -> Option<String> {
        self.number(label).filter(|n| n.chars().all(|c| c.is_ascii_digit())).map(String::from)
    }
}

pub(crate) fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sin mayúsculas ni tildes, letra por letra: las posiciones no cambian.
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c.to_lowercase().next().unwrap_or(c) {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

pub(crate) fn plain(s: &str) -> String {
    fold(&squeeze(s))
}

/// Solo letras y números: «LULO BANK S A» y «LULO BANK SA» son el mismo.
pub(crate) fn letters(s: &str) -> String {
    plain(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Lo que sigue a una etiqueta, en su misma línea o en la siguiente.
fn after(body: &str, label: &str) -> Option<String> {
    let lines: Vec<String> = body.lines().map(squeeze).filter(|l| !l.is_empty()).collect();
    lines.iter().enumerate().find_map(|(n, line)| {
        let folded = fold(line);
        let end = folded[..folded.find(label)? + label.len()].chars().count();
        let rest: String = line.chars().skip(end).collect();
        let rest = rest.trim_matches(|c: char| c == ':' || c.is_whitespace());
        let found = if rest.is_empty() { lines.get(n + 1)?.as_str() } else { rest };
        Some(found.chars().take(60).collect::<String>().trim().to_string())
    })
}

pub(crate) fn first_amount(text: &str) -> Option<i64> {
    let at = text.find('$')? + 1;
    let number: String = text[at..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    parse_cop(number.trim_end_matches(['.', ','])).filter(|a| *a > 0)
}
