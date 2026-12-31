//! Email intake (#23): the rules for turning a mailbox's messages into tickets. A message is
//! read (MIME: multipart, base64 and quoted-printable, encoded-word headers, UTF-8 and Latin-1),
//! its body made safe (HTML becomes plain text: scripts, styles and remote images are never kept,
//! so nothing is run or fetched), its sender's address found, and a ticket reference looked for
//! in the subject so replies thread onto their ticket. IMAP settings: the mailbox the PSA server
//! polls (Microsoft 365 and Gmail sign-in with OAuth come later; for now IMAP with a password or
//! an app password).

use serde::{Deserialize, Serialize};

pub const INTAKE_POLL_DEFAULT_MIN: i64 = 2;
/// The largest message taken (bigger ones are logged and left in the mailbox).
pub const INTAKE_MESSAGE_MAX: usize = 25 * 1024 * 1024;
/// At most this many new messages per check (the rest come at the next one).
pub const INTAKE_BATCH: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImapSecurity {
    /// IMAP over TLS (port 993).
    #[default]
    Tls,
    /// No encryption: only to this computer (a test mailbox), never over a network.
    Plain,
}

impl ImapSecurity {
    pub fn key(self) -> &'static str {
        match self {
            ImapSecurity::Tls => "tls",
            ImapSecurity::Plain => "plain",
        }
    }
    pub fn from_key(s: &str) -> ImapSecurity {
        if s == "plain" {
            ImapSecurity::Plain
        } else {
            ImapSecurity::Tls
        }
    }
}

/// The intake mailbox as the screens see it. The password is never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntakeSettings {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub security: ImapSecurity,
    pub username: String,
    pub folder: String,
    pub poll_minutes: i64,
}

impl Default for IntakeSettings {
    fn default() -> Self {
        IntakeSettings { enabled: false, host: String::new(), port: 993, security: ImapSecurity::Tls, username: String::new(), folder: "INBOX".into(), poll_minutes: INTAKE_POLL_DEFAULT_MIN }
    }
}

fn is_local(host: &str) -> bool {
    matches!(host.trim().to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]")
}

pub fn validate_intake_settings(s: &IntakeSettings) -> Result<IntakeSettings, String> {
    let host = s.host.trim().to_string();
    let username = s.username.trim().to_string();
    let folder = if s.folder.trim().is_empty() { "INBOX".to_string() } else { s.folder.trim().to_string() };
    if host.chars().any(|c| c.is_whitespace() || c.is_control() || c == '/') || host.len() > 253 {
        return Err("Give the mail server's name, such as imap.example.com (no spaces or slashes).".into());
    }
    if !(1..=65535).contains(&s.port) {
        return Err("The port is a number from 1 to 65535 (993 for IMAP over TLS).".into());
    }
    if !(1..=60).contains(&s.poll_minutes) {
        return Err("Check the mailbox every 1 to 60 minutes.".into());
    }
    if [&username, &folder].iter().any(|x| x.chars().any(|c| c.is_control()) || x.len() > 256) {
        return Err("The user name and folder cannot hold line breaks.".into());
    }
    if s.security == ImapSecurity::Plain && !host.is_empty() && !is_local(&host) {
        return Err("Without TLS the password would cross the network readable; plain IMAP is only allowed to this computer (localhost). Choose TLS.".into());
    }
    if s.enabled && (host.is_empty() || username.is_empty()) {
        return Err("Give the mail server and the user name before turning email intake on.".into());
    }
    Ok(IntakeSettings { host, username, folder, ..s.clone() })
}

// ------------------------------------------------------------ reading a message

/// One attachment of a message.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MailAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// A message as the intake uses it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedMail {
    pub message_id: String,
    pub from_addr: String,
    pub from_name: String,
    pub subject: String,
    /// Plain text, safe to show: from the text part, else made from the HTML part.
    pub text: String,
    /// Remote images in the HTML that were not loaded.
    pub remote_images: usize,
    pub attachments: Vec<MailAttachment>,
    /// The sender says it is an automatic reply (out of office, bounce): never a ticket.
    pub auto_reply: bool,
}

fn split_head(raw: &[u8]) -> (&[u8], &[u8]) {
    for (i, w) in raw.windows(4).enumerate() {
        if w == b"\r\n\r\n" {
            return (&raw[..i], &raw[i + 4..]);
        }
    }
    for (i, w) in raw.windows(2).enumerate() {
        if w == b"\n\n" {
            return (&raw[..i], &raw[i + 2..]);
        }
    }
    (raw, &[])
}

/// Headers, unfolded: (lower-case name, raw value).
fn headers(head: &[u8]) -> Vec<(String, String)> {
    let text = latin1_or_utf8(head);
    let mut out: Vec<(String, String)> = vec![];
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.starts_with([' ', '\t']) {
            if let Some(last) = out.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            out.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    out
}

fn header<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|x| x.0 == name).map(|x| x.1.as_str())
}

fn latin1_or_utf8(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// Bytes in `charset` as text (UTF-8 and ASCII; Latin-1 and Windows-1252 as Latin-1; anything
/// else as UTF-8 with replacements).
fn decode_charset(b: &[u8], charset: &str) -> String {
    let cs = charset.trim().trim_matches('"').to_ascii_lowercase();
    if matches!(cs.as_str(), "iso-8859-1" | "latin1" | "latin-1" | "windows-1252" | "cp1252" | "iso-8859-15") {
        return b.iter().map(|&c| c as char).collect();
    }
    String::from_utf8_lossy(b).into_owned()
}

/// Base64, ignoring line breaks and anything not in the alphabet.
pub fn decode_base64(s: &[u8]) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s {
        if c == b'=' {
            break;
        }
        let Some(v) = val(c) else { continue };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Quoted-printable; `header` also turns `_` into a space (encoded words).
pub fn decode_qp(s: &[u8], header: bool) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'=' {
            if i + 2 < s.len() {
                if let (Some(a), Some(b)) = (hex(s[i + 1]), hex(s[i + 2])) {
                    out.push(a * 16 + b);
                    i += 3;
                    continue;
                }
            }
            // A soft line break: "=" at the end of a line.
            let rest = &s[i + 1..];
            if rest.starts_with(b"\r\n") {
                i += 3;
                continue;
            }
            if rest.starts_with(b"\n") {
                i += 2;
                continue;
            }
            out.push(c);
        } else if header && c == b'_' {
            out.push(b' ');
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// A header value with its `=?charset?B|Q?...?=` words decoded.
pub fn decode_words(v: &str) -> String {
    let mut out = String::new();
    let mut rest = v;
    let mut last_was_word = false;
    while let Some(start) = rest.find("=?") {
        let (before, from) = rest.split_at(start);
        let parsed = (|| {
            let inner = &from[2..];
            let (charset, inner) = inner.split_once('?')?;
            let (enc, inner) = inner.split_once('?')?;
            let end = inner.find("?=")?;
            let data = &inner[..end];
            let bytes = match enc.to_ascii_uppercase().as_str() {
                "B" => decode_base64(data.as_bytes()),
                "Q" => decode_qp(data.as_bytes(), true),
                _ => return None,
            };
            Some((decode_charset(&bytes, charset.split('*').next().unwrap_or("")), 2 + charset.len() + 1 + enc.len() + 1 + end + 2))
        })();
        match parsed {
            Some((text, used)) => {
                // Whitespace between two encoded words is dropped.
                if !(last_was_word && before.trim().is_empty()) {
                    out.push_str(before);
                }
                out.push_str(&text);
                rest = &from[used..];
                last_was_word = true;
            }
            None => {
                out.push_str(before);
                out.push_str("=?");
                rest = &from[2..];
                last_was_word = false;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A parameter of a structured header (`charset`, `boundary`, `filename`, `name`).
fn param(v: &str, name: &str) -> Option<String> {
    for part in v.split(';').skip(1) {
        let (k, val) = part.split_once('=')?;
        let k = k.trim().to_ascii_lowercase();
        if k == name || k == format!("{name}*") {
            let val = val.trim().trim_matches('"').to_string();
            // RFC 2231: charset''percent-encoded.
            if k.ends_with('*') {
                if let Some((_, enc)) = val.split_once("''") {
                    let mut b = vec![];
                    let raw = enc.as_bytes();
                    let mut i = 0;
                    while i < raw.len() {
                        if raw[i] == b'%' && i + 2 < raw.len() {
                            if let Ok(x) = u8::from_str_radix(&enc[i + 1..i + 3], 16) {
                                b.push(x);
                                i += 3;
                                continue;
                            }
                        }
                        b.push(raw[i]);
                        i += 1;
                    }
                    return Some(String::from_utf8_lossy(&b).into_owned());
                }
            }
            return Some(decode_words(&val));
        }
    }
    None
}

/// The address and display name of a From header: `"Lee Ito" <Lee@Acme.example>` gives
/// ("lee@acme.example", "Lee Ito").
pub fn parse_address(v: &str) -> (String, String) {
    let v = decode_words(v);
    let (addr, name) = match (v.rfind('<'), v.rfind('>')) {
        (Some(a), Some(b)) if a < b => (v[a + 1..b].to_string(), v[..a].trim().trim_matches('"').trim().to_string()),
        _ => (v.split_whitespace().find(|w| w.contains('@')).unwrap_or("").trim_matches(|c| c == '(' || c == ')').to_string(), String::new()),
    };
    let addr = addr.trim().to_ascii_lowercase();
    let ok = addr.matches('@').count() == 1 && !addr.starts_with('@') && !addr.ends_with('@') && !addr.chars().any(|c| c.is_whitespace() || c.is_control());
    (if ok { addr } else { String::new() }, name)
}

struct Walk {
    text: Option<String>,
    html: Option<String>,
    attachments: Vec<MailAttachment>,
}

fn body_bytes(h: &[(String, String)], body: &[u8]) -> Vec<u8> {
    match header(h, "content-transfer-encoding").unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "base64" => decode_base64(body),
        "quoted-printable" => decode_qp(body, false),
        _ => body.to_vec(),
    }
}

fn walk(raw: &[u8], depth: usize, w: &mut Walk) {
    let (head, body) = split_head(raw);
    let h = headers(head);
    let ctype_full = header(&h, "content-type").unwrap_or("text/plain").to_string();
    let ctype = ctype_full.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let disp = header(&h, "content-disposition").unwrap_or("").to_string();
    if ctype.starts_with("multipart/") && depth < 10 {
        let Some(b) = param(&ctype_full, "boundary") else { return };
        let delim = format!("--{b}");
        let text = body;
        let mut parts: Vec<&[u8]> = vec![];
        let mut pos: Option<usize> = None;
        let mut i = 0;
        while i + delim.len() <= text.len() {
            let at_line_start = i == 0 || text[i - 1] == b'\n';
            if at_line_start && &text[i..i + delim.len()] == delim.as_bytes() {
                if let Some(p) = pos {
                    let mut end = i;
                    if end > p && text[end - 1] == b'\n' {
                        end -= 1;
                    }
                    if end > p && text[end - 1] == b'\r' {
                        end -= 1;
                    }
                    parts.push(&text[p..end]);
                }
                let after = i + delim.len();
                if text[after..].starts_with(b"--") {
                    pos = None;
                    break;
                }
                let nl = text[after..].iter().position(|&c| c == b'\n').map(|x| after + x + 1).unwrap_or(text.len());
                pos = Some(nl);
                i = nl;
                continue;
            }
            i += 1;
        }
        if let Some(p) = pos {
            parts.push(&text[p..]);
        }
        for p in parts {
            walk(p, depth + 1, w);
        }
        return;
    }
    let filename = param(&disp, "filename").or_else(|| param(&ctype_full, "name"));
    let attachment = disp.trim().to_ascii_lowercase().starts_with("attachment") || (filename.is_some() && !ctype.starts_with("text/"));
    let data = body_bytes(&h, body);
    if attachment || !(ctype == "text/plain" || ctype == "text/html") {
        if ctype == "message/rfc822" && !attachment {
            walk(&data, depth + 1, w);
            return;
        }
        w.attachments.push(MailAttachment { filename: safe_filename(filename.as_deref().unwrap_or("attachment"), &ctype), content_type: ctype, data });
        return;
    }
    let cs = param(&ctype_full, "charset").unwrap_or_else(|| "utf-8".into());
    let text = decode_charset(&data, &cs);
    if ctype == "text/html" {
        if w.html.is_none() {
            w.html = Some(text);
        }
    } else if w.text.is_none() {
        w.text = Some(text);
    }
}

/// A file name safe to save: no folders, no control or reserved characters, not empty.
pub fn safe_filename(name: &str, ctype: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')).collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim().to_string();
    let cleaned: String = cleaned.chars().take(120).collect();
    if cleaned.is_empty() {
        let ext = match ctype {
            "application/pdf" => ".pdf",
            "image/png" => ".png",
            "image/jpeg" => ".jpg",
            _ => ".bin",
        };
        format!("attachment{ext}")
    } else {
        cleaned
    }
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" | "#39" => '\'',
        "nbsp" => ' ',
        n if n.starts_with("#x") || n.starts_with("#X") => return u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
        n if n.starts_with('#') => return n[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => return None,
    })
}

/// HTML as plain text: `<script>`, `<style>`, `<head>` and comments dropped with their content,
/// blocks and `<br>` as line breaks, every other tag removed, entities decoded. Returns the text
/// and how many remote images (`<img src="http...">`) there were; none is ever fetched.
pub fn html_to_text(html: &str) -> (String, usize) {
    let lower = html.to_ascii_lowercase();
    let b = html.as_bytes();
    let mut out = String::new();
    let mut remote = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if lower[i..].starts_with("<!--") {
                i = lower[i..].find("-->").map(|x| i + x + 3).unwrap_or(b.len());
                continue;
            }
            let end = lower[i..].find('>').map(|x| i + x).unwrap_or(b.len());
            let tag = &lower[i + 1..end.min(lower.len())];
            let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if !tag.starts_with('/') && matches!(name.as_str(), "script" | "style" | "head" | "title" | "noscript" | "template" | "iframe" | "object") {
                let close = format!("</{name}");
                i = lower[end.min(lower.len())..].find(&close).map(|x| end + x).map(|x| lower[x..].find('>').map(|y| x + y + 1).unwrap_or(b.len())).unwrap_or(b.len());
                continue;
            }
            if name == "img" {
                let src = tag.split("src=").nth(1).unwrap_or("").trim_start_matches(['"', '\'']);
                if src.starts_with("http:") || src.starts_with("https:") || src.starts_with("//") {
                    remote += 1;
                }
            }
            if matches!(name.as_str(), "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "blockquote" | "table" | "ul" | "ol" | "hr") {
                out.push('\n');
            }
            if name == "td" || name == "th" {
                out.push(' ');
            }
            i = end + 1;
        } else if b[i] == b'&' {
            let semi = html[i..].find(';').filter(|&x| x <= 10);
            match semi.and_then(|x| entity(&html[i + 1..i + x]).map(|c| (c, x))) {
                Some((c, x)) => {
                    out.push(c);
                    i += x + 1;
                }
                None => {
                    out.push('&');
                    i += 1;
                }
            }
        } else {
            let ch = html[i..].chars().next().unwrap_or(' ');
            out.push(if ch == '\n' || ch == '\r' || ch == '\t' { ' ' } else { ch });
            i += ch.len_utf8();
        }
    }
    (tidy(&out), remote)
}

/// Line breaks as \n, no control characters, spaces within lines squeezed, at most one blank line
/// in a row, trimmed.
pub fn tidy(s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = vec![];
    for line in s.split('\n') {
        let clean: String = line.chars().filter(|c| !c.is_control() || *c == '\t').collect();
        let squeezed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        let keep_indent = !clean.trim().is_empty() && clean.starts_with('>');
        let l = if keep_indent { clean.trim_end().to_string() } else { squeezed };
        if l.is_empty() && lines.last().is_some_and(|x| x.is_empty()) {
            continue;
        }
        lines.push(l);
    }
    lines.join("\n").trim().to_string()
}

/// A reply without the quoted history below it ("On ... wrote:", "-----Original Message-----",
/// Outlook's "From: ... Sent: ..." block, and lines quoted with ">").
pub fn strip_quoted(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut cut = lines.len();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let outlook = t.starts_with("From:") && lines.get(i + 1).is_some_and(|n| n.trim().starts_with("Sent:") || n.trim().starts_with("Date:"));
        if (t.starts_with("On ") && t.ends_with("wrote:")) || t.contains("-----Original Message-----") || outlook {
            cut = i;
            break;
        }
    }
    let kept: Vec<&str> = lines[..cut].iter().copied().filter(|l| !l.trim_start().starts_with('>')).collect();
    let s = tidy(&kept.join("\n"));
    if s.is_empty() {
        tidy(text)
    } else {
        s
    }
}

/// Text cut to the note limit, saying so.
pub fn cap_text(s: &str) -> String {
    let max = crate::NOTE_MAX - 100;
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}\n\n(The email was longer; the rest was cut.)")
}

/// Reads a whole message.
pub fn parse_mail(raw: &[u8]) -> ParsedMail {
    let (head, _) = split_head(raw);
    let h = headers(head);
    let (from_addr, from_name) = parse_address(header(&h, "from").unwrap_or(""));
    let subject = tidy(&decode_words(header(&h, "subject").unwrap_or("")));
    let message_id = header(&h, "message-id").unwrap_or("").trim().trim_matches(['<', '>']).trim().to_string();
    let auto_sub = header(&h, "auto-submitted").map(|v| !v.trim().eq_ignore_ascii_case("no")).unwrap_or(false);
    let precedence = header(&h, "precedence").map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "bulk" | "junk" | "auto_reply")).unwrap_or(false);
    let auto_reply = auto_sub || precedence || header(&h, "x-autoreply").is_some() || header(&h, "x-autorespond").is_some() || from_addr.starts_with("mailer-daemon@") || from_addr.starts_with("postmaster@");
    let mut w = Walk { text: None, html: None, attachments: vec![] };
    walk(raw, 0, &mut w);
    let (html_text, remote_images) = w.html.as_deref().map(html_to_text).unwrap_or_default();
    let text = match w.text {
        Some(t) if !t.trim().is_empty() => tidy(&t),
        _ => html_text,
    };
    ParsedMail { message_id, from_addr, from_name, subject, text, remote_images, attachments: w.attachments, auto_reply }
}

/// The ticket number a subject refers to: the reference in the company's look (`T-000123`,
/// any case, not inside a longer word), or `[123]` / `[#123]` in brackets.
pub fn find_reference(subject: &str, prefix: &str) -> Option<i64> {
    let s = subject.to_ascii_lowercase();
    let p = prefix.to_ascii_lowercase();
    let digits_at = |from: usize| -> Option<i64> {
        let d: String = s[from..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if d.is_empty() || d.len() > 12 {
            return None;
        }
        let after = s[from + d.len()..].chars().next();
        if after.is_some_and(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        d.parse().ok().filter(|n| *n > 0)
    };
    if !p.is_empty() {
        let mut from = 0;
        while let Some(x) = s[from..].find(&p) {
            let at = from + x;
            let before_ok = at == 0 || !s[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric());
            if before_ok {
                if let Some(n) = digits_at(at + p.len()) {
                    return Some(n);
                }
            }
            from = at + p.len().max(1);
        }
    }
    let mut from = 0;
    while let Some(x) = s[from..].find('[') {
        let at = from + x + 1;
        let start = if s[at..].starts_with('#') { at + 1 } else { at };
        if let Some(n) = digits_at(start) {
            let end = start + n.to_string().len();
            if s[end..].starts_with(']') {
                return Some(n);
            }
        }
        from = at;
    }
    None
}

/// A key that is the same for the same message however often it is seen: its Message-ID, or a
/// hash of the whole message when it has none.
pub fn message_key(message_id: &str, raw: &[u8]) -> String {
    if !message_id.trim().is_empty() {
        return format!("id:{}", message_id.trim().to_ascii_lowercase());
    }
    // FNV-1a 64 twice (forward and with the length mixed in): good enough to tell messages apart.
    let mut a: u64 = 0xcbf29ce484222325;
    let mut b: u64 = 0x84222325cbf29ce4 ^ raw.len() as u64;
    for &c in raw {
        a = (a ^ c as u64).wrapping_mul(0x100000001b3);
        b = (b ^ c as u64).wrapping_mul(0x100000001b3).rotate_left(5);
    }
    format!("hash:{a:016x}{b:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_checked() {
        let ok = IntakeSettings { host: " imap.example.com ".into(), username: "help@example.com".into(), enabled: true, ..Default::default() };
        assert_eq!(validate_intake_settings(&ok).unwrap().host, "imap.example.com");
        assert!(validate_intake_settings(&IntakeSettings { security: ImapSecurity::Plain, ..ok.clone() }).unwrap_err().contains("only allowed to this computer"));
        assert!(validate_intake_settings(&IntakeSettings { security: ImapSecurity::Plain, host: "127.0.0.1".into(), ..ok.clone() }).is_ok());
        assert!(validate_intake_settings(&IntakeSettings { poll_minutes: 0, ..ok.clone() }).is_err());
        assert!(validate_intake_settings(&IntakeSettings { port: 70000, ..ok.clone() }).is_err());
        assert!(validate_intake_settings(&IntakeSettings { host: "".into(), ..ok.clone() }).unwrap_err().contains("before turning"));
        assert_eq!(validate_intake_settings(&IntakeSettings { folder: " ".into(), ..ok }).unwrap().folder, "INBOX");
    }

    #[test]
    fn decoders() {
        assert_eq!(decode_base64(b"SGVs\r\nbG8="), b"Hello");
        assert_eq!(decode_qp(b"caf=C3=A9 =\r\nbar", false), "café bar".as_bytes());
        assert_eq!(decode_words("=?UTF-8?B?Q2Fmw6k=?= =?utf-8?Q?_ouvert?="), "Café ouvert");
        assert_eq!(decode_words("Re: =?iso-8859-1?q?Caf=E9?= now"), "Re: Café now");
        assert_eq!(decode_words("no =?bad"), "no =?bad");
        assert_eq!(parse_address("\"Lee Ito\" <Lee@Acme.Example>"), ("lee@acme.example".into(), "Lee Ito".into()));
        assert_eq!(parse_address("lee@acme.example"), ("lee@acme.example".into(), String::new()));
        assert_eq!(parse_address("nobody"), (String::new(), String::new()));
    }

    #[test]
    fn html_becomes_safe_text() {
        let (t, remote) = html_to_text(
            "<html><head><title>x</title><style>p{}</style></head><body><p>Hello&nbsp;<b>there</b> &amp; welcome</p><script>alert('x')</script>\
             <img src=\"https://tracker.example/p.gif\"><img src='cid:logo'><div>Line two<br>Line three</div><!-- <script>bad</script> --></body></html>",
        );
        assert_eq!(t, "Hello there & welcome\n\nLine two\nLine three");
        assert_eq!(remote, 1, "the tracking pixel is counted, never fetched; an inline cid image is not remote");
        assert!(!t.contains("alert") && !t.contains("p{}"));
        assert_eq!(html_to_text("<SCRIPT type=x>evil()</SCRIPT >ok").0, "ok");
        assert_eq!(html_to_text("a &#233; &#x41; &bogus; <").0, "a é A &bogus;");
    }

    #[test]
    fn a_multipart_message_with_an_attachment() {
        let raw = b"From: =?utf-8?Q?L=C3=A9e?= Ito <lee@acme.example>\r\nTo: help@msp.example\r\nSubject: Printer\r\n =?utf-8?B?b2ZmbGluZQ==?=\r\nMessage-ID: <abc@acme.example>\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"XX\"\r\n\r\npreamble\r\n--XX\r\nContent-Type: multipart/alternative; boundary=YY\r\n\r\n--YY\r\n\
Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe printer is offline =E2=80=94 again.\r\n--YY\r\nContent-Type: text/html\r\n\r\n<p>The printer</p>\r\n--YY--\r\n\
--XX\r\nContent-Type: application/pdf; name=\"report.pdf\"\r\nContent-Disposition: attachment; filename=\"../../report.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0x\r\n--XX--\r\n";
        let m = parse_mail(raw);
        assert_eq!((m.from_addr.as_str(), m.from_name.as_str()), ("lee@acme.example", "Lée Ito"));
        assert_eq!(m.subject, "Printer offline");
        assert_eq!(m.message_id, "abc@acme.example");
        assert_eq!(m.text, "The printer is offline — again.");
        assert_eq!(m.attachments.len(), 1);
        assert_eq!((m.attachments[0].filename.as_str(), m.attachments[0].data.as_slice()), ("report.pdf", b"%PDF-1".as_slice()), "no folders in the name");
        assert!(!m.auto_reply);
    }

    #[test]
    fn html_only_and_auto_replies() {
        let raw = b"From: a@b.example\nSubject: x\nContent-Type: text/html; charset=iso-8859-1\nAuto-Submitted: auto-replied\n\n<p>Caf\xe9</p><script>x()</script><img src=http://e/x.png>";
        let m = parse_mail(raw);
        assert_eq!((m.text.as_str(), m.remote_images, m.auto_reply), ("Café", 1, true));
    }

    #[test]
    fn references_in_subjects() {
        assert_eq!(find_reference("Re: Printer [T-000123]", "T-"), Some(123));
        assert_eq!(find_reference("RE: t-000045 still broken", "T-"), Some(45));
        assert_eq!(find_reference("Fwd: CAT-000045", "T-"), None, "not inside another word");
        assert_eq!(find_reference("T-12abc", "T-"), None);
        assert_eq!(find_reference("Re: [#77] thing", "T-"), Some(77));
        assert_eq!(find_reference("Re: [77]", ""), Some(77));
        assert_eq!(find_reference("Order 1234", ""), None);
        assert_eq!(find_reference("Re: nothing", "T-"), None);
    }

    #[test]
    fn replies_lose_their_quoted_history() {
        assert_eq!(strip_quoted("Thanks, that worked.\n\nOn Mon, Dec 14, 2026 at 9:00 AM Help <h@x> wrote:\n> old\n> text"), "Thanks, that worked.");
        assert_eq!(strip_quoted("Still broken\nFrom: Help\nSent: Monday\nold"), "Still broken");
        assert_eq!(strip_quoted("> only quoted"), "> only quoted", "never empty");
    }

    #[test]
    fn keys_and_names() {
        assert_eq!(message_key(" <X@Y> ".trim_matches(['<', '>', ' ']), b"a"), "id:x@y");
        assert_eq!(message_key("", b"abc"), message_key("", b"abc"));
        assert_ne!(message_key("", b"abc"), message_key("", b"abd"));
        assert_eq!(safe_filename("C:\\x\\..\\evil<>.exe", "x"), "evil.exe");
        assert_eq!(safe_filename("...", "application/pdf"), "attachment.pdf");
        assert!(cap_text(&"x".repeat(30_000)).ends_with("the rest was cut.)"));
    }
}
