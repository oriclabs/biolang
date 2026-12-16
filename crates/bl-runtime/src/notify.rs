use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};

// ── Registration ─────────────────────────────────────────────────

pub fn notify_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("notify", Arity::Exact(1)),
        ("slack", Arity::Range(1, 2)),
        ("teams", Arity::Range(1, 2)),
        ("telegram", Arity::Range(1, 3)),
        ("discord", Arity::Range(1, 2)),
        ("email", Arity::Range(3, 4)),
    ]
}

pub fn is_notify_builtin(name: &str) -> bool {
    matches!(
        name,
        "notify" | "slack" | "teams" | "telegram" | "discord" | "email"
    )
}

pub fn call_notify_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "notify" => builtin_notify(args),
        "slack" => builtin_slack(args),
        "teams" => builtin_teams(args),
        "telegram" => builtin_telegram(args),
        "discord" => builtin_discord(args),
        "email" => builtin_email(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown notify builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────

fn env_var(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("environment variable {name} is not set"),
            None,
        )
    })
}

fn post_json(url: &str, body: &str) -> Result<String> {
    let agent = crate::http::shared_agent();
    let resp = agent
        .post(url)
        .set("Content-Type", "application/json")
        .send_string(body)
        .map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("notification failed: {e}"),
                None,
            )
        })?;
    let status = resp.status();
    let text = resp.into_string().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        // Single retry
        let resp2 = agent
            .post(url)
            .set("Content-Type", "application/json")
            .send_string(body)
            .map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("notification failed after retry: {e}"),
                    None,
                )
            })?;
        let status2 = resp2.status();
        if (200..300).contains(&status2) {
            Ok(resp2.into_string().unwrap_or_default())
        } else {
            Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("notification failed with status {status2} (first attempt: {status})"),
                None,
            ))
        }
    }
}

/// Extract a message string from a Value. If it's a Record, format it as
/// structured fields; otherwise convert to string.
fn extract_message(val: &Value) -> String {
    match val {
        Value::Str(s) => s.clone(),
        Value::Record(map) => format_record_message(map),
        other => format!("{other}"),
    }
}

/// Format a record into a readable notification message.
fn format_record_message(map: &RecordMap) -> String {
    let mut parts = Vec::new();
    if let Some(Value::Str(title)) = map.get("title") {
        parts.push(title.clone());
    }
    if let Some(Value::Str(status)) = map.get("status") {
        parts.push(format!("Status: {status}"));
    }
    if let Some(Value::Str(msg)) = map.get("message") {
        parts.push(msg.clone());
    }
    // Append any "fields" record
    if let Some(Value::Record(fields)) = map.get("fields") {
        for (k, v) in fields.iter() {
            parts.push(format!("{k}: {v}"));
        }
    }
    if parts.is_empty() {
        // Fall back to listing all keys
        for (k, v) in map {
            parts.push(format!("{k}: {v}"));
        }
    }
    parts.join("\n")
}

// ── Slack ────────────────────────────────────────────────────────

/// Format a Value as Slack Block Kit JSON.
fn slack_payload(val: &Value, webhook: Option<&str>) -> Result<(String, String)> {
    let url = match webhook {
        Some(u) => u.to_string(),
        None => env_var("SLACK_WEBHOOK")?,
    };

    let body = match val {
        Value::Record(map) => {
            let mut blocks = Vec::new();

            if let Some(Value::Str(title)) = map.get("title") {
                blocks.push(serde_json::json!({
                    "type": "header",
                    "text": {"type": "plain_text", "text": title}
                }));
            }

            let mut fields_md = Vec::new();
            if let Some(Value::Str(status)) = map.get("status") {
                fields_md.push(format!("*Status:* {status}"));
            }
            if let Some(Value::Str(msg)) = map.get("message") {
                fields_md.push(msg.clone());
            }
            if let Some(Value::Record(fields)) = map.get("fields") {
                for (k, v) in fields.iter() {
                    fields_md.push(format!("*{k}:* {v}"));
                }
            }
            if !fields_md.is_empty() {
                blocks.push(serde_json::json!({
                    "type": "section",
                    "text": {"type": "mrkdwn", "text": fields_md.join("\n")}
                }));
            }
            if blocks.is_empty() {
                // Fallback: plain text
                serde_json::json!({"text": format_record_message(map)}).to_string()
            } else {
                serde_json::json!({"blocks": blocks}).to_string()
            }
        }
        _ => {
            let text = extract_message(val);
            serde_json::json!({"text": text}).to_string()
        }
    };

    Ok((url, body))
}

fn builtin_slack(args: Vec<Value>) -> Result<Value> {
    let (url, body) = match args.len() {
        1 => slack_payload(&args[0], None)?,
        _ => {
            let webhook = match &args[0] {
                Value::Str(s) => s.as_str(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "slack() first argument must be a webhook URL string",
                        None,
                    ))
                }
            };
            slack_payload(&args[1], Some(webhook))?
        }
    };

    post_json(&url, &body)?;
    Ok(Value::Nil)
}

// ── Teams ────────────────────────────────────────────────────────

fn teams_payload(val: &Value, webhook: Option<&str>) -> Result<(String, String)> {
    let url = match webhook {
        Some(u) => u.to_string(),
        None => env_var("TEAMS_WEBHOOK")?,
    };

    let body = match val {
        Value::Record(map) => {
            let title = map.get("title").map(|v| format!("{v}")).unwrap_or_default();
            let text = extract_message(val);

            let mut facts = Vec::new();
            if let Some(Value::Record(fields)) = map.get("fields") {
                for (k, v) in fields.iter() {
                    facts.push(serde_json::json!({"name": k, "value": format!("{v}")}));
                }
            }

            let mut card = serde_json::json!({
                "@type": "MessageCard",
                "@context": "http://schema.org/extensions",
                "themeColor": "7C3AED",
                "summary": if title.is_empty() { text.clone() } else { title.clone() },
                "sections": [{
                    "activityTitle": title,
                    "text": text,
                }]
            });
            if !facts.is_empty() {
                card["sections"][0]["facts"] = serde_json::json!(facts);
            }
            card.to_string()
        }
        _ => {
            let text = extract_message(val);
            serde_json::json!({
                "@type": "MessageCard",
                "@context": "http://schema.org/extensions",
                "themeColor": "7C3AED",
                "text": text
            })
            .to_string()
        }
    };

    Ok((url, body))
}

fn builtin_teams(args: Vec<Value>) -> Result<Value> {
    let (url, body) = match args.len() {
        1 => teams_payload(&args[0], None)?,
        _ => {
            let webhook = match &args[0] {
                Value::Str(s) => s.as_str(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "teams() first argument must be a webhook URL string",
                        None,
                    ))
                }
            };
            teams_payload(&args[1], Some(webhook))?
        }
    };

    post_json(&url, &body)?;
    Ok(Value::Nil)
}

// ── Telegram ─────────────────────────────────────────────────────

fn builtin_telegram(args: Vec<Value>) -> Result<Value> {
    let (token, chat_id, message) = match args.len() {
        1 => {
            // telegram(message) — read config from env
            let token = env_var("TELEGRAM_BOT_TOKEN")?;
            let chat_id = env_var("TELEGRAM_CHAT_ID")?;
            let msg = extract_message(&args[0]);
            (token, chat_id, msg)
        }
        2 => {
            // telegram(chat_id, message) — token from env
            let token = env_var("TELEGRAM_BOT_TOKEN")?;
            let chat_id = match &args[0] {
                Value::Str(s) => s.clone(),
                Value::Int(n) => n.to_string(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "telegram() chat_id must be a string or integer",
                        None,
                    ))
                }
            };
            let msg = extract_message(&args[1]);
            (token, chat_id, msg)
        }
        _ => {
            // telegram(token, chat_id, message)
            let token = match &args[0] {
                Value::Str(s) => s.clone(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "telegram() token must be a string",
                        None,
                    ))
                }
            };
            let chat_id = match &args[1] {
                Value::Str(s) => s.clone(),
                Value::Int(n) => n.to_string(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "telegram() chat_id must be a string or integer",
                        None,
                    ))
                }
            };
            let msg = extract_message(&args[2]);
            (token, chat_id, msg)
        }
    };

    let url = format!("https://api.telegram.org/bot{token}/sendMessage");

    // Telegram supports Markdown formatting
    let parse_mode = "Markdown";
    let body = serde_json::json!({"chat_id": chat_id, "text": message, "parse_mode": parse_mode})
        .to_string();

    post_json(&url, &body)?;
    Ok(Value::Nil)
}

// ── Discord ──────────────────────────────────────────────────────

fn discord_payload(val: &Value, webhook: Option<&str>) -> Result<(String, String)> {
    let url = match webhook {
        Some(u) => u.to_string(),
        None => env_var("DISCORD_WEBHOOK")?,
    };

    let body = match val {
        Value::Record(map) => {
            let title = map.get("title").map(|v| format!("{v}")).unwrap_or_default();

            let mut fields = Vec::new();
            if let Some(Value::Record(flds)) = map.get("fields") {
                for (k, v) in flds.iter() {
                    fields.push(serde_json::json!({
                        "name": k,
                        "value": format!("{v}"),
                        "inline": true
                    }));
                }
            }

            let mut embed = serde_json::json!({
                "color": 8076015,
            });
            if !title.is_empty() {
                embed["title"] = serde_json::json!(title);
            }
            let desc = extract_message(val);
            if !desc.is_empty() {
                embed["description"] = serde_json::json!(desc);
            }
            if !fields.is_empty() {
                embed["fields"] = serde_json::json!(fields);
            }
            serde_json::json!({"embeds": [embed]}).to_string()
        }
        _ => {
            let text = extract_message(val);
            serde_json::json!({"content": text}).to_string()
        }
    };

    Ok((url, body))
}

fn builtin_discord(args: Vec<Value>) -> Result<Value> {
    let (url, body) = match args.len() {
        1 => discord_payload(&args[0], None)?,
        _ => {
            let webhook = match &args[0] {
                Value::Str(s) => s.as_str(),
                _ => {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "discord() first argument must be a webhook URL string",
                        None,
                    ))
                }
            };
            discord_payload(&args[1], Some(webhook))?
        }
    };

    post_json(&url, &body)?;
    Ok(Value::Nil)
}

// ── Email (SMTP) ─────────────────────────────────────────────────

fn builtin_email(args: Vec<Value>) -> Result<Value> {
    let to = match &args[0] {
        Value::Str(s) => s.clone(),
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "email() `to` must be a string",
                None,
            ))
        }
    };
    let subject = match &args[1] {
        Value::Str(s) => s.clone(),
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "email() `subject` must be a string",
                None,
            ))
        }
    };
    let body = match &args[2] {
        Value::Str(s) => s.clone(),
        Value::Record(map) => format_record_message(map),
        other => format!("{other}"),
    };
    // The fourth argument, {cc: "a@x" | ["a@x", "b@y"]}, was accepted and
    // never read.
    let cc = email_cc(args.get(3))?;

    let smtp_host = env_var("SMTP_HOST")?;
    let smtp_port: u16 = std::env::var("SMTP_PORT")
        .unwrap_or_else(|_| "587".to_string())
        .parse()
        .unwrap_or(587);
    let smtp_user = env_var("SMTP_USER")?;
    let smtp_pass = env_var("SMTP_PASS")?;
    let from = std::env::var("SMTP_FROM").unwrap_or_else(|_| smtp_user.clone());

    let recipients: Vec<String> = std::iter::once(to.clone())
        .chain(cc.iter().cloned())
        .collect();
    let msg = email_message(&from, &to, &cc, &subject, &body);
    smtp_deliver(
        &smtp_host,
        smtp_port,
        &smtp_user,
        &smtp_pass,
        &from,
        &recipients,
        &msg,
    )?;
    Ok(Value::Nil)
}

use bl_apis::net::rustls;

/// A connection SMTP talks over: plain TCP until STARTTLS, then TLS.
enum SmtpConn {
    Plain(std::net::TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>>),
}

impl std::io::Read for SmtpConn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            SmtpConn::Plain(s) => s.read(buf),
            SmtpConn::Tls(s) => s.read(buf),
        }
    }
}

impl std::io::Write for SmtpConn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            SmtpConn::Plain(s) => s.write(buf),
            SmtpConn::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            SmtpConn::Plain(s) => s.flush(),
            SmtpConn::Tls(s) => s.flush(),
        }
    }
}

fn smtp_error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message, None)
}

/// Wraps `tcp` in TLS for `host`, checking the server's certificate the way
/// every HTTPS request does (bl_apis::net::tls_config).
fn smtp_tls(tcp: std::net::TcpStream, host: &str) -> Result<SmtpConn> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| smtp_error(format!("SMTP host '{host}' is not a valid TLS name: {e}")))?;
    let conn = rustls::ClientConnection::new(bl_apis::net::tls_config(), name)
        .map_err(|e| smtp_error(format!("SMTP TLS setup failed: {e}")))?;
    let mut tls = rustls::StreamOwned::new(conn, tcp);
    // Finish the handshake now, so a bad certificate is reported as such
    // rather than as a failed write later.
    while tls.conn.is_handshaking() {
        tls.conn
            .complete_io(&mut tls.sock)
            .map_err(|e| smtp_error(format!("SMTP TLS handshake with {host} failed: {e}")))?;
    }
    Ok(SmtpConn::Tls(Box::new(tls)))
}

/// Sends `msg` (headers and body, ended with "\r\n.") through the SMTP server
/// at `host:port`, logging in as `user`.
///
/// The credentials only ever go over an encrypted connection: port 465 is
/// TLS from the first byte; any other port must offer STARTTLS, and the
/// session is upgraded before AUTH. A server that offers neither gets no
/// password; the call fails instead.
fn smtp_deliver(
    host: &str,
    port: u16,
    user: &str,
    pass: &str,
    from: &str,
    recipients: &[String],
    msg: &str,
) -> Result<()> {
    use std::io::BufReader;
    use std::net::TcpStream;

    let tcp = TcpStream::connect((host, port))
        .map_err(|e| smtp_error(format!("SMTP connection failed: {e}")))?;
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(15)))
        .ok();
    tcp.set_write_timeout(Some(std::time::Duration::from_secs(15)))
        .ok();

    let implicit_tls = port == 465;
    let stream = if implicit_tls {
        smtp_tls(tcp, host)?
    } else {
        SmtpConn::Plain(tcp)
    };
    let mut conn = BufReader::new(stream);

    smtp_expect(&mut conn, None, "greeting", '2')?;
    let ehlo = smtp_expect(&mut conn, Some("EHLO biolang"), "EHLO", '2')?;

    if !implicit_tls {
        let offers_starttls = ehlo.iter().any(|line| {
            line.get(4..)
                .is_some_and(|rest| rest.trim().eq_ignore_ascii_case("STARTTLS"))
        });
        if !offers_starttls {
            let _ = smtp_command(&mut conn, "QUIT");
            return Err(smtp_error(format!(
                "SMTP server {host}:{port} does not offer STARTTLS, so email() will not send \
                 the password over an unencrypted connection. Use the server's TLS port \
                 (SMTP_PORT=465) or its STARTTLS port (usually 587)."
            )));
        }
        smtp_expect(&mut conn, Some("STARTTLS"), "STARTTLS", '2')?;
        if !conn.buffer().is_empty() {
            return Err(smtp_error(
                "SMTP server sent data before the TLS handshake; refusing to continue".into(),
            ));
        }
        let tcp = match conn.into_inner() {
            SmtpConn::Plain(tcp) => tcp,
            SmtpConn::Tls(_) => unreachable!("STARTTLS is only sent on a plain connection"),
        };
        conn = BufReader::new(smtp_tls(tcp, host)?);
        smtp_expect(&mut conn, Some("EHLO biolang"), "EHLO after STARTTLS", '2')?;
    }

    smtp_expect(&mut conn, Some("AUTH LOGIN"), "AUTH LOGIN", '3')?;
    smtp_expect(
        &mut conn,
        Some(&base64_encode(user.as_bytes())),
        "AUTH user",
        '3',
    )?;
    let auth = smtp_command(&mut conn, &base64_encode(pass.as_bytes()))?;
    if !auth.0.starts_with('2') {
        return Err(smtp_error(format!(
            "SMTP auth failed: {}",
            auth.1.join(" ")
        )));
    }

    smtp_expect(
        &mut conn,
        Some(&format!("MAIL FROM:<{from}>")),
        "MAIL FROM",
        '2',
    )?;
    for recipient in recipients {
        let (code, lines) = smtp_command(&mut conn, &format!("RCPT TO:<{recipient}>"))?;
        if !code.starts_with('2') {
            return Err(smtp_error(format!(
                "SMTP refused recipient {recipient}: {}",
                lines.join(" ")
            )));
        }
    }
    smtp_expect(&mut conn, Some("DATA"), "DATA", '3')?;
    let (code, lines) = smtp_command(&mut conn, msg)?;
    if !code.starts_with('2') {
        return Err(smtp_error(format!("SMTP send failed: {}", lines.join(" "))));
    }
    let _ = smtp_command(&mut conn, "QUIT");
    Ok(())
}

/// The `cc` addresses from email()'s options record: one address or a list.
fn email_cc(options: Option<&Value>) -> Result<Vec<String>> {
    fn wrong<T>(what: String) -> Result<T> {
        Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("email() {what}"),
            None,
        ))
    }
    let options = match options {
        None | Some(Value::Nil) => return Ok(Vec::new()),
        Some(Value::Record(map)) | Some(Value::Map(map)) => map,
        Some(other) => {
            return wrong(format!(
                "options must be a Record such as {{cc: \"a@example.org\"}}, got {}",
                other.type_of()
            ))
        }
    };
    let address = |value: &Value| match value {
        Value::Str(s) if s.contains('@') && !s.contains(['\r', '\n', '<', '>']) => Ok(s.clone()),
        other => wrong(format!("cc must be email addresses, got {other}")),
    };
    match options.get("cc") {
        None | Some(Value::Nil) => Ok(Vec::new()),
        Some(Value::List(items)) => items.iter().map(address).collect(),
        Some(single) => Ok(vec![address(single)?]),
    }
}

/// The message email() sends, headers and body, ended for SMTP DATA.
fn email_message(from: &str, to: &str, cc: &[String], subject: &str, body: &str) -> String {
    let cc_header = if cc.is_empty() {
        String::new()
    } else {
        format!("Cc: {}\r\n", cc.join(", "))
    };
    format!(
        "From: {from}\r\nTo: {to}\r\n{cc_header}Subject: {subject}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n."
    )
}

/// One SMTP reply, all its lines: the three-digit code and the lines' text.
/// A line whose fourth character is '-' is followed by more of the reply.
fn smtp_reply(reader: &mut impl std::io::BufRead) -> Result<(String, Vec<String>)> {
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| smtp_error(format!("SMTP read error: {e}")))?;
        if n == 0 {
            return Err(smtp_error("SMTP server closed the connection".into()));
        }
        let line = line.trim_end_matches(['\r', '\n']).to_string();
        let more = line.as_bytes().get(3) == Some(&b'-');
        lines.push(line);
        if !more {
            break;
        }
    }
    let code = lines
        .last()
        .map(|l| l.chars().take(3).collect())
        .unwrap_or_default();
    Ok((code, lines))
}

/// Sends one command line and reads its reply.
fn smtp_command<S: std::io::Read + std::io::Write>(
    conn: &mut std::io::BufReader<S>,
    cmd: &str,
) -> Result<(String, Vec<String>)> {
    use std::io::Write;
    let writer = conn.get_mut();
    writer
        .write_all(format!("{cmd}\r\n").as_bytes())
        .and_then(|_| writer.flush())
        .map_err(|e| smtp_error(format!("SMTP write error: {e}")))?;
    smtp_reply(conn)
}

/// Sends `cmd` (or, with None, only reads) and fails unless the reply code
/// starts with `class`. Returns the reply's lines.
fn smtp_expect<S: std::io::Read + std::io::Write>(
    conn: &mut std::io::BufReader<S>,
    cmd: Option<&str>,
    what: &str,
    class: char,
) -> Result<Vec<String>> {
    let (code, lines) = match cmd {
        Some(cmd) => smtp_command(conn, cmd)?,
        None => smtp_reply(conn)?,
    };
    if !code.starts_with(class) {
        return Err(smtp_error(format!(
            "SMTP {what} failed: {}",
            lines.join(" ")
        )));
    }
    Ok(lines)
}

fn base64_encode(input: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ── notify() — smart router ─────────────────────────────────────

fn builtin_notify(args: Vec<Value>) -> Result<Value> {
    let provider = std::env::var("BIOLANG_NOTIFY").unwrap_or_default();

    match provider.to_lowercase().as_str() {
        "slack" => builtin_slack(args),
        "teams" => builtin_teams(args),
        "telegram" => builtin_telegram(args),
        "discord" => builtin_discord(args),
        "email" => {
            // For email via notify(), use NOTIFY_EMAIL_TO and NOTIFY_EMAIL_SUBJECT
            let to = env_var("NOTIFY_EMAIL_TO")?;
            let subject = std::env::var("NOTIFY_EMAIL_SUBJECT")
                .unwrap_or_else(|_| "BioLang Notification".to_string());
            let body_val = args.into_iter().next().unwrap_or(Value::Nil);
            let body_str = extract_message(&body_val);
            builtin_email(vec![
                Value::Str(to),
                Value::Str(subject),
                Value::Str(body_str),
            ])
        }
        "" => {
            // No provider configured — print to stderr as fallback
            let msg = extract_message(&args[0]);
            eprintln!("[notify] {msg}");
            Ok(Value::Nil)
        }
        other => Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "unknown BIOLANG_NOTIFY provider '{other}' (expected: slack, teams, telegram, discord, email)"
            ),
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_copies_the_cc_addresses() {
        let mut options = RecordMap::new();
        options.insert(
            "cc".to_string(),
            Value::List(
                vec![
                    Value::Str("b@example.org".into()),
                    Value::Str("c@example.org".into()),
                ]
                .into(),
            ),
        );
        let cc = email_cc(Some(&Value::Record(options.into()))).unwrap();
        assert_eq!(cc, ["b@example.org", "c@example.org"]);
        let message = email_message("me@example.org", "a@example.org", &cc, "Done", "ok");
        assert!(
            message.contains("\r\nCc: b@example.org, c@example.org\r\n"),
            "{message}"
        );
        let plain = email_message("me@example.org", "a@example.org", &[], "Done", "ok");
        assert!(!plain.contains("Cc:"), "{plain}");

        let mut one = RecordMap::new();
        one.insert("cc".to_string(), Value::Str("b@example.org".into()));
        assert_eq!(
            email_cc(Some(&Value::Record(one.into()))).unwrap(),
            ["b@example.org"]
        );
        assert!(email_cc(None).unwrap().is_empty());
        let mut bad = RecordMap::new();
        bad.insert("cc".to_string(), Value::Str("b@x\r\nBcc: e@x".into()));
        assert!(email_cc(Some(&Value::Record(bad.into()))).is_err());
        assert!(email_cc(Some(&Value::Int(1))).is_err());
    }

    /// A server that does not offer STARTTLS on a plain port never sees AUTH:
    /// the password must not cross an unencrypted connection.
    #[test]
    fn email_refuses_to_log_in_without_tls() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .ok();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            writer.write_all(b"220 fake ESMTP\r\n").unwrap();
            let mut seen = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let line = line.trim_end().to_string();
                let reply: &[u8] = if line.starts_with("EHLO") {
                    b"250-fake\r\n250-AUTH LOGIN PLAIN\r\n250 8BITMIME\r\n"
                } else if line.starts_with("AUTH") {
                    b"334 VXNlcm5hbWU6\r\n"
                } else if line == "QUIT" {
                    b"221 bye\r\n"
                } else {
                    b"250 ok\r\n"
                };
                seen.push(line.clone());
                let _ = writer.write_all(reply);
                if line == "QUIT" {
                    break;
                }
            }
            seen
        });
        let err = smtp_deliver(
            "127.0.0.1",
            port,
            "user",
            "secret",
            "me@example.org",
            &["a@example.org".to_string()],
            "Subject: x\r\n\r\nbody\r\n.",
        )
        .unwrap_err();
        assert!(err.to_string().contains("STARTTLS"), "{err}");
        let seen = server.join().unwrap();
        assert!(
            !seen
                .iter()
                .any(|l| l.starts_with("AUTH") || l.contains(&base64_encode(b"secret"))),
            "credentials were sent: {seen:?}"
        );
    }
}
