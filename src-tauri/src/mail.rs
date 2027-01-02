//! Revisión del correo por IMAP. Solo lee, y solo baja los comprobantes del calendario, los avisos de los bancos y la nómina.
use crate::{trm, Data};
use chrono::{Duration, FixedOffset, NaiveDate};
use finanzas_core::{bills, db, month::today, payslip, tx, Connection};
use imap::{types::Fetch, Session};
use mail_parser::{decoders::html::html_to_text, MessageParser, MimeHeaders, PartType};
use serde::Serialize;
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::Mutex,
};

const HOST: &str = "imap.gmail.com";
const SERVICE: &str = "app.finanzas.personal";
const DAYS_BACK: i64 = 25;
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const HEADERS: &str = "(UID INTERNALDATE BODY.PEEK[HEADER.FIELDS (MESSAGE-ID FROM SUBJECT AUTHENTICATION-RESULTS)])";

type Res<T> = Result<T, String>;

fn key(user: &str) -> Res<keyring::Entry> {
    keyring::Entry::new(SERVICE, user).map_err(|e| format!("No se pudo usar el Llavero: {e}"))
}

/// Comprueba la contraseña con Gmail y la guarda en el Llavero.
pub fn connect(data: &Data, user: &str, password: &str) -> Res<()> {
    let password: String = password.chars().filter(|c| !c.is_whitespace()).collect();
    let _ = login(user, &password)?.logout();
    key(user)?.set_password(&password).map_err(|e| format!("No se pudo guardar en el Llavero: {e}"))?;
    db::set_setting(&data.conn.lock().unwrap(), "mail_user", user).map_err(|e| e.to_string())
}

pub fn disconnect(data: &Data) -> Res<()> {
    let conn = data.conn.lock().unwrap();
    if let Some(user) = db::setting(&conn, "mail_user").map_err(|e| e.to_string())?.filter(|u| !u.is_empty()) {
        match key(&user)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(format!("No se pudo borrar del Llavero: {e}")),
        }
    }
    db::set_setting(&conn, "mail_user", "").map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Checked {
    /// Lo que se clasificó solo.
    pub marked: Vec<String>,
    /// Movimientos nuevos, también los que quedan por clasificar.
    added: i64,
}

/// Revisa el correo y registra lo que encuentre.
pub fn check(data: &Data) -> Res<Checked> {
    let user = db::setting(&data.conn.lock().unwrap(), "mail_user").map_err(|e| e.to_string())?.unwrap_or_default();
    if user.is_empty() {
        return Err("Conecta primero tu correo en Ajustes".into());
    }
    let password = key(&user)?.get_password().map_err(|e| format!("No se pudo leer la contraseña del Llavero: {e}"))?;
    let mut session = login(&user, &password)?;
    let count = || tx::count(&data.conn.lock().unwrap()).map_err(|e| e.to_string());
    let before = count()?;
    let marked = scan(&mut session, &data.conn, today(), trm::fetch);
    let _ = session.logout();
    Ok(Checked { marked: marked?, added: count()? - before })
}

fn login(user: &str, password: &str) -> Res<Session<native_tls::TlsStream<TcpStream>>> {
    let offline = |e: &dyn std::fmt::Display| format!("No se pudo conectar con Gmail: {e}");
    let addr = (HOST, 993).to_socket_addrs().map_err(|e| offline(&e))?.next().ok_or_else(|| offline(&"sin dirección"))?;
    let tcp = TcpStream::connect_timeout(&addr, TIMEOUT).map_err(|e| offline(&e))?;
    tcp.set_read_timeout(Some(TIMEOUT)).and(tcp.set_write_timeout(Some(TIMEOUT))).map_err(|e| offline(&e))?;
    let tls = native_tls::TlsConnector::new().map_err(|e| offline(&e))?.connect(HOST, tcp).map_err(|e| offline(&e))?;
    let mut client = imap::Client::new(tls);
    client.read_greeting().map_err(|e| offline(&e))?;
    client.login(user, password).map_err(|(e, _)| match e {
        imap::Error::No(_) => "Gmail rechazó el correo o la contraseña de aplicación".into(),
        e => offline(&e),
    })
}

fn scan<T: Read + Write>(
    session: &mut Session<T>, conn: &Mutex<Connection>, today: NaiveDate, rate: impl Fn(NaiveDate) -> Res<i64>,
) -> Res<Vec<String>> {
    let mail = |e: imap::Error| format!("Gmail no respondió bien: {e}");
    let core = |e: finanzas_core::Error| e.to_string();

    // «Todos» incluye lo archivado y su nombre depende del idioma de la cuenta.
    let boxes = session.list(None, Some("*")).map_err(mail)?;
    let all = boxes
        .iter()
        .find(|n| n.attributes().iter().any(|a| format!("{a:?}").contains("All")))
        .map_or("INBOX", |n| n.name())
        .to_string();
    session.examine(&all).map_err(mail)?;

    let senders = bills::senders(&conn.lock().unwrap()).map_err(core)?;
    let safe = |s: &String| s.chars().all(|c| c.is_ascii_alphanumeric() || "@.-_+".contains(c));
    let from: Vec<String> = senders.into_iter().filter(safe).collect();
    if from.is_empty() {
        return Ok(vec![]);
    }
    let since = (today - Duration::days(DAYS_BACK)).format("%d-%b-%Y");
    let mut uids: Vec<u32> = session
        .uid_search(format!("SINCE {since} X-GM-RAW \"from:({})\"", from.join(" OR ")))
        .map_err(mail)?
        .into_iter()
        .collect();
    if uids.is_empty() {
        return Ok(vec![]);
    }
    uids.sort_unstable();
    let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");

    let mut wanted = Vec::new();
    for f in session.uid_fetch(set, HEADERS).map_err(mail)?.iter() {
        let (Some(uid), Some(email)) = (f.uid, read_headers(f)) else { continue };
        let conn = conn.lock().unwrap();
        if bills::wants(&conn, &email).map_err(core)? {
            wanted.push((uid, email));
        } else {
            bills::doubt(&conn, &email).map_err(core)?;
        }
    }
    wanted.sort_by_key(|(_, e)| e.at);
    let mut marked = Vec::new();
    let mut no_rate = None;
    for (uid, email) in wanted {
        let fetched = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])").map_err(mail)?;
        let Some(raw) = fetched.iter().find_map(|f| f.body()) else { continue };
        let text = if payslip::is_payslip(&email) { read_pdf(raw) } else { read_text(raw) }.unwrap_or_default();
        let missing = bills::needs_rate(&conn.lock().unwrap(), &email, &text).map_err(core)?;
        if let Some(date) = missing {
            match rate(date) {
                Ok(rate) => bills::set_rate(&conn.lock().unwrap(), date, rate).map_err(core)?,
                Err(e) => no_rate = Some(e),
            }
        }
        marked.extend(bills::from_email(&mut conn.lock().unwrap(), &email, &text).map_err(core)?);
    }
    match no_rate {
        Some(e) if marked.is_empty() => Err(e),
        _ => Ok(marked),
    }
}

fn read_headers(f: &Fetch) -> Option<bills::Email> {
    let raw = f.header()?;
    let m = MessageParser::default().parse(raw)?;
    let from = m.from()?.first()?.address()?.to_lowercase();
    Some(bills::Email {
        id: m.message_id()?.to_string(),
        subject: m.subject().unwrap_or_default().to_string(),
        at: f.internal_date()?.with_timezone(&FixedOffset::west_opt(5 * 3600)?).naive_local(),
        verified: signed_by_sender(&String::from_utf8_lossy(raw), &from),
        from,
    })
}

/// Gmail comprobó que el correo salió del dominio que dice. Vale solo el primer resultado: lo pone Gmail,
/// y los de abajo los pudo escribir cualquiera.
fn signed_by_sender(headers: &str, from: &str) -> bool {
    let unfolded = headers.replace("\r\n ", " ").replace("\r\n\t", " ").to_lowercase();
    let Some(result) = unfolded.lines().find_map(|l| l.strip_prefix("authentication-results:")) else { return false };
    let Some(domain) = from.rsplit('@').next() else { return false };
    if !result.trim_start().starts_with("mx.google.com") {
        return false;
    }
    let same = |d: &str| {
        let d = d.trim_matches(|c: char| !c.is_alphanumeric());
        d == domain || (d.contains('.') && domain.ends_with(&format!(".{d}")))
    };
    result.split(';').map(str::trim).any(|part| {
        let value = |key: &str| part.split_whitespace().find_map(|w| w.strip_prefix(key));
        (part.starts_with("dmarc=pass") && value("header.from=").is_some_and(same))
            || (part.starts_with("dkim=pass")
                && (value("header.i=").and_then(|v| v.rsplit('@').next()).is_some_and(same) || value("header.d=").is_some_and(same)))
    })
}

fn read_text(raw: &[u8]) -> Option<String> {
    let m = MessageParser::default().parse(raw)?;
    let html = m.html_bodies().find_map(|p| match &p.body {
        PartType::Html(html) => Some(html),
        _ => None,
    });
    match html {
        // Los bancos escriben en tablas; sin el salto, cada etiqueta queda pegada al valor de la celda siguiente.
        Some(html) => Some(html_to_text(&html.replace("</td>", "<br></td>").replace("</TD>", "<br></TD>"))),
        None => m.body_text(0).map(|t| t.into_owned()),
    }
}

fn read_pdf(raw: &[u8]) -> Option<String> {
    let m = MessageParser::default().parse(raw)?;
    let pdf = m.attachments().find(|a| a.attachment_name().is_some_and(|n| n.to_lowercase().ends_with(".pdf")))?.contents();
    // El lector entra en pánico con algunos archivos dañados.
    std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(pdf).ok()).ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    const AUTH: &str = "Authentication-Results: mx.google.com;\r\n dkim=pass header.i=@nu.com.co header.s=s1;\r\n dmarc=pass (p=REJECT) header.from=nu.com.co\r\n";

    #[test]
    fn only_the_first_result_from_gmail_counts() {
        assert!(signed_by_sender(AUTH, "nu@nu.com.co"));
        assert!(!signed_by_sender(AUTH, "nu@otro.com"));
        assert!(!signed_by_sender("Subject: hola\r\n", "nu@nu.com.co"));
        let forged = format!("Authentication-Results: mx.google.com; dkim=fail header.i=@nu.com.co\r\n{AUTH}");
        assert!(!signed_by_sender(&forged, "nu@nu.com.co"));
        let apple = "Authentication-Results: mx.google.com; dkim=pass header.i=@email.apple.com header.s=a\r\n";
        assert!(signed_by_sender(apple, "no_reply@email.apple.com"));
    }

    #[test]
    fn each_table_cell_is_its_own_line() {
        let raw = b"Content-Type: text/html; charset=utf-8\r\n\r\n<table><tr><td><b>Comercio</b></td><td>PAN &amp; CAF\xc3\x89</td></tr><tr><td>Fecha</td></tr></table>";
        let lines: Vec<String> = read_text(raw).unwrap().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        assert_eq!(lines, ["Comercio", "PAN & CAFÉ", "Fecha"]);
    }

    /// Un Gmail de mentira: un comprobante de la luz, un aviso que no es un pago y una compra.
    fn fake_gmail(listener: TcpListener) -> std::thread::JoinHandle<Vec<String>> {
        let mail = |id: &str, subject: &str, body: &str| {
            let (auth, from) = match id {
                "claude" => (AUTH.replace("nu.com.co", "mail.anthropic.com"), "invoice+statements@mail.anthropic.com"),
                _ => (AUTH.to_string(), "nu@nu.com.co"),
            };
            let head = format!("{auth}From: X <{from}>\r\nSubject: {subject}\r\nMessage-ID: <{id}@nu>\r\n");
            let full = format!("{head}Content-Type: text/html; charset=utf-8\r\n\r\n<html><body>{body}</body></html>");
            (format!("{head}\r\n"), full)
        };
        std::thread::spawn(move || {
            let (mut out, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(out.try_clone().unwrap()).lines();
            let mails = [
                mail("luz", "Tu comprobante de pago de servicio.", "<p><b>Monto:</b> $63.400,00</p><p>Empresa: Enel Codensa Luz</p>"),
                mail("fondos", "Faltan fondos para pagar en TIENDA", "<p>Tu compra por $90.000,00 se rechazó</p>"),
                mail("super", "Pagaste en TIENDA con Cuenta Nu", "<p>La cantidad de: $90.000,00</p>"),
                mail("claude", "Your receipt from Anthropic, PBC #1", "<p>$20.00 Paid January 7, 2027</p><p>Claude Pro</p><p>Amount paid $20.00</p>"),
            ];
            out.write_all(b"* OK listo\r\n").unwrap();
            let mut seen = Vec::new();
            while let Some(Ok(line)) = lines.next() {
                let (tag, cmd) = line.split_once(' ').unwrap();
                seen.push(cmd.to_string());
                let mut reply = String::new();
                if cmd.starts_with("LIST") {
                    reply = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Todos\"\r\n".into();
                } else if cmd.starts_with("EXAMINE") {
                    reply = "* 4 EXISTS\r\n".into();
                } else if cmd.starts_with("UID SEARCH") {
                    reply = "* SEARCH 1 2 3 4\r\n".into();
                } else if cmd.starts_with("UID FETCH 1,2,3,4") {
                    for (n, (head, _)) in mails.iter().enumerate() {
                        reply += &format!(
                            "* {0} FETCH (UID {0} INTERNALDATE \"08-Jan-2027 02:00:00 +0000\" BODY[HEADER.FIELDS (MESSAGE-ID FROM SUBJECT AUTHENTICATION-RESULTS)] {{{1}}}\r\n{2})\r\n",
                            n + 1, head.len(), head
                        );
                    }
                } else if let Some(n) = cmd.strip_prefix("UID FETCH ").and_then(|c| c.split(' ').next()?.parse::<usize>().ok()) {
                    reply = format!("* {n} FETCH (UID {n} BODY[] {{{}}}\r\n{})\r\n", mails[n - 1].1.len(), mails[n - 1].1);
                }
                out.write_all(format!("{reply}{tag} OK listo\r\n").as_bytes()).unwrap();
                if cmd.starts_with("LOGOUT") {
                    break;
                }
            }
            seen
        })
    }

    #[test]
    fn reads_only_the_receipts_and_marks_them() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = fake_gmail(listener);
        let conn = db::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../../fixtures/pagos.sql")).unwrap();
        conn.execute_batch(
            "INSERT INTO categories (id, parent_id, name, kind, fixed) VALUES (99, 3, 'Luz', 'expense', 1), (98, 4, 'Claude', 'expense', 1);
             INSERT INTO plan_items (id, name, side, category_id) VALUES (1, 'Luz', 'expense', 99), (2, 'Claude', 'expense', 98);
             INSERT INTO plan_values (item_id, valid_from, value) VALUES (1, '2026-12-01', 8000000), (2, '2026-12-01', 8000000);",
        )
        .unwrap();
        bills::link(&conn).unwrap();
        let conn = Mutex::new(conn);

        let mut client = imap::Client::new(TcpStream::connect(address).unwrap());
        client.read_greeting().unwrap();
        let mut session = client.login("yo", "clave").map_err(|e| e.0).unwrap();
        let day = "2027-01-08".parse().unwrap();
        assert_eq!(scan(&mut session, &conn, day, |_| Err("sin TRM".into())).unwrap(), ["Luz"]);
        assert_eq!(scan(&mut session, &conn, day, |_| Err("sin TRM".into())).unwrap_err(), "sin TRM");
        let marked = scan(&mut session, &conn, day, |_| Ok(400_000)).unwrap();
        session.logout().unwrap();
        assert_eq!(marked, ["Claude Pro"]);
        let january = bills::agenda(&conn.lock().unwrap(), "2027-01".parse().unwrap(), "2027-01".parse().unwrap(), "2027-01-08".parse().unwrap()).unwrap();
        let luz = january.iter().find(|d| d.name == "Luz").unwrap();
        // Las 2 a. m. en UTC todavía son del 7 en Bogotá.
        assert_eq!((luz.status, luz.paid_amount, luz.paid_on.as_deref()), ("paid", Some(6_340_000), Some("2027-01-07")));

        let claude = january.iter().find(|d| d.name == "Claude Pro").unwrap();
        assert_eq!((claude.status, claude.paid_amount), ("paid", Some(8_000_000)));

        let left = finanzas_core::classify::pending(&conn.lock().unwrap()).unwrap();
        assert_eq!(left.iter().map(|p| (p.tx.merchant.as_deref(), p.tx.amount)).collect::<Vec<_>>(), [(Some("TIENDA"), 9_000_000)]);

        let seen = server.join().unwrap();
        assert!(seen.iter().any(|c| c.contains("[Gmail]/Todos")), "{seen:?}");
        assert!(!seen.iter().any(|c| c.starts_with("UID FETCH 2")), "no baja el cuerpo de otros correos");
    }
}
