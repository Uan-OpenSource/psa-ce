//! Answers as text for people: a list of records becomes a table, a record becomes "name: value"
//! lines. `--json` gives the answer itself.

use serde_json::Value;

/// The widest a table's cell gets; the whole of it is in `--json` and in the single-record reads.
const CELL: usize = 44;

fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(o) => o.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| format!("{} {}", words(k), plain(v))).collect::<Vec<_>>().join(", "),
        n => n.to_string(),
    }
}

/// Text from a ticket may come from outside: control characters (terminal escape codes) are
/// taken out, line breaks and tabs kept.
fn safe(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

fn words(key: &str) -> String {
    key.replace('_', " ")
}

fn cut(s: &str) -> String {
    let one: String = safe(s).split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= CELL {
        one
    } else {
        one.chars().take(CELL - 1).collect::<String>() + "\u{2026}"
    }
}

fn table(rows: &[Value], out: &mut String) {
    let mut cols: Vec<&String> = vec![];
    for r in rows {
        for k in r.as_object().into_iter().flat_map(|o| o.keys()) {
            if !cols.contains(&k) {
                cols.push(k);
            }
        }
    }
    let mut lines: Vec<Vec<String>> = vec![cols.iter().map(|c| words(c).to_uppercase()).collect()];
    lines.extend(rows.iter().map(|r| cols.iter().map(|c| cut(&plain(&r[c.as_str()]))).collect()));
    let wide: Vec<usize> = (0..cols.len()).map(|i| lines.iter().map(|l| l[i].chars().count()).max().unwrap_or(0)).collect();
    for l in lines {
        let line: String = l.iter().zip(&wide).map(|(c, w)| format!("{c}{}  ", " ".repeat(w - c.chars().count()))).collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
}

/// A ticket's history reads as a thread, not a table: the notes are the point of it.
fn history(rows: &[Value], out: &mut String) {
    for e in rows {
        let internal = if e["internal"] == true { " (internal)" } else { "" };
        let head = [plain(&e["when"]), plain(&e["who"]), plain(&e["title"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
        out.push_str(&format!("- {}{internal}\n", safe(&head)));
        for l in safe(&plain(&e["body"])).lines() {
            out.push_str(&format!("    {l}\n"));
        }
    }
}

pub fn render(v: &Value) -> String {
    let mut out = String::new();
    let Some(o) = v.as_object() else {
        match v.as_array() {
            Some(a) if a.first().is_some_and(Value::is_object) => table(a, &mut out),
            Some(a) => a.iter().for_each(|x| out.push_str(&format!("{}\n", safe(&plain(x))))),
            None => out.push_str(&format!("{}\n", safe(&plain(v)))),
        }
        return out;
    };
    // The short facts first, then each list under its name.
    let list = |v: &Value| v.as_array().is_some_and(|a| a.first().is_some_and(Value::is_object)) || v.is_object();
    for (k, x) in o.iter().filter(|(_, x)| !list(x)) {
        match x {
            Value::Array(a) if a.is_empty() => out.push_str(&format!("No {}.\n", words(k))),
            Value::Array(a) if a.len() > 8 => {
                out.push_str(&format!("{}:\n", words(k)));
                a.iter().for_each(|x| out.push_str(&format!("  {}\n", safe(&plain(x)))));
            }
            _ => out.push_str(&format!("{}: {}\n", words(k), safe(&plain(x)))),
        }
    }
    let only = o.len() == 1;
    for (k, x) in o.iter().filter(|(_, x)| list(x)) {
        if !only {
            out.push_str(&format!("\n{}\n", words(k).to_uppercase()));
        }
        match x.as_array() {
            Some(a) if k == "history" => history(a, &mut out),
            Some(a) => table(a, &mut out),
            None => out.push_str(&render(x)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_line_up_and_an_escape_code_in_a_ticket_does_not_reach_the_terminal() {
        let t = render(&json!({ "tickets": [{ "ticket": "T-1", "title": "a\u{1b}[31mred" }, { "ticket": "T-22", "title": "x", "due": "today" }] }));
        assert_eq!(t, "TICKET  TITLE     DUE\nT-1     a[31mred\nT-22    x         today\n");
        assert_eq!(render(&json!({ "tickets": [] })), "No tickets.\n");
    }
}
