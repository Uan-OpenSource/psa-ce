//! The placeholder engine for every template (#78): `{name}` holes, `{{` and `}}` for a brace.
//! Rules: an unknown placeholder or an unclosed `{` is an error when a template is saved; a known
//! placeholder with no value renders empty and is reported (the preview warns), except the ones
//! that are empty by design (`optional`).

use std::collections::BTreeMap;

/// One placeholder a template may use, as documented on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placeholder {
    pub name: &'static str,
    pub meaning: &'static str,
    pub example: &'static str,
    /// Empty by design (a payment link, a tax number): never a warning.
    pub optional: bool,
}

pub const fn ph(name: &'static str, meaning: &'static str, example: &'static str) -> Placeholder {
    Placeholder { name, meaning, example, optional: false }
}

pub const fn ph_opt(name: &'static str, meaning: &'static str, example: &'static str) -> Placeholder {
    Placeholder { name, meaning, example, optional: true }
}

/// What the placeholders stand for in one rendering.
#[derive(Debug, Clone, Default)]
pub struct Values(BTreeMap<&'static str, String>);

impl Values {
    pub fn new() -> Values {
        Values::default()
    }
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Values {
        self.0.insert(name, value.into());
        self
    }
    pub fn set(&mut self, name: &'static str, value: impl Into<String>) {
        self.0.insert(name, value.into());
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(|s| s.as_str())
    }
}

/// A rendered text and the placeholders that had no value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rendered {
    pub text: String,
    pub missing: Vec<String>,
}

enum Piece<'a> {
    Text(String),
    Hole(&'a str),
}

fn pieces(text: &str) -> Result<Vec<Piece<'_>>, String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        match b[i] {
            b'{' if b.get(i + 1) == Some(&b'{') => {
                cur.push('{');
                i += 2;
            }
            b'}' if b.get(i + 1) == Some(&b'}') => {
                cur.push('}');
                i += 2;
            }
            b'{' => {
                let rest = &text[i + 1..];
                let Some(end) = rest.find(['}', '{', '\n']).filter(|&e| rest.as_bytes()[e] == b'}') else {
                    let shown: String = text[i..].chars().take(20).collect();
                    return Err(format!("\"{}\" has a {{ with no closing }}. Write {{{{ to print a brace.", shown.trim_end()));
                };
                let name = &rest[..end];
                if name.is_empty() || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') {
                    return Err(format!("{{{name}}} is not a placeholder name (lower-case letters, digits and _). Write {{{{ to print a brace."));
                }
                if !cur.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut cur)));
                }
                out.push(Piece::Hole(name));
                i += 1 + end + 1;
            }
            b'}' => return Err("A single } cannot stand alone. Write }} to print a brace.".to_string()),
            _ => {
                // Copy one whole character.
                let ch = text[i..].chars().next().expect("a character");
                cur.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    if !cur.is_empty() {
        out.push(Piece::Text(cur));
    }
    Ok(out)
}

/// `Ok` when the text is well formed and uses only `allowed` placeholders. `what` names the
/// field in the sentence ("The subject").
pub fn check_text(text: &str, allowed: &[Placeholder], what: &str) -> Result<(), String> {
    for p in pieces(text).map_err(|e| format!("{what}: {e}"))? {
        if let Piece::Hole(n) = p {
            if !allowed.iter().any(|a| a.name == n) {
                let known: Vec<String> = allowed.iter().map(|a| format!("{{{}}}", a.name)).collect();
                let known = if known.is_empty() { "this text takes no placeholders".to_string() } else { format!("known here: {}", known.join(", ")) };
                return Err(format!("{what}: {{{n}}} is not a placeholder ({known})."));
            }
        }
    }
    Ok(())
}

/// The text with every placeholder replaced. A placeholder with no (or an empty) value prints
/// nothing and is listed once in `missing`, unless it is optional.
pub fn render_text(text: &str, values: &Values, allowed: &[Placeholder]) -> Rendered {
    let mut r = Rendered::default();
    let Ok(ps) = pieces(text) else {
        // Never saved this way; show the text as it is rather than lose it.
        r.text = text.to_string();
        return r;
    };
    for p in ps {
        match p {
            Piece::Text(t) => r.text.push_str(&t),
            Piece::Hole(n) => {
                let v = values.get(n).unwrap_or("");
                if v.is_empty() {
                    let optional = allowed.iter().any(|a| a.name == n && a.optional);
                    if !optional && !r.missing.iter().any(|m| m == n) {
                        r.missing.push(n.to_string());
                    }
                }
                r.text.push_str(v);
            }
        }
    }
    r
}

/// The placeholders a text uses, in order, once each.
pub fn used_in(text: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for p in pieces(text).unwrap_or_default() {
        if let Piece::Hole(n) = p {
            if !v.iter().any(|x| x == n) {
                v.push(n.to_string());
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &[Placeholder] = &[ph("name", "who", "Pat"), ph_opt("link", "a link", "https://x")];

    #[test]
    fn holes_are_replaced_and_braces_can_be_printed() {
        let v = Values::new().with("name", "Pat");
        let r = render_text("Hi {name}, {{not a hole}} {link}!", &v, A);
        assert_eq!(r.text, "Hi Pat, {not a hole} !");
        assert!(r.missing.is_empty(), "link is optional");
    }

    #[test]
    fn a_missing_value_renders_empty_and_is_reported_once() {
        let r = render_text("{name}{name} and {name}", &Values::new(), A);
        assert_eq!(r.text, " and ");
        assert_eq!(r.missing, vec!["name".to_string()]);
        let r = render_text("{name}", &Values::new().with("name", ""), A);
        assert_eq!(r.missing, vec!["name".to_string()], "an empty value counts as missing");
    }

    #[test]
    fn unknown_and_broken_placeholders_are_save_errors() {
        assert!(check_text("Hi {name} {link}", A, "The body").is_ok());
        let e = check_text("Hi {nme}", A, "The body").unwrap_err();
        assert!(e.starts_with("The body: {nme} is not a placeholder") && e.contains("{name}"), "{e}");
        assert!(check_text("Hi {name", A, "The body").unwrap_err().contains("no closing"));
        assert!(check_text("Hi {Name}", A, "The body").unwrap_err().contains("not a placeholder name"));
        assert!(check_text("Hi } there", A, "The body").unwrap_err().contains("single }"));
        assert!(check_text("Hi {} there", A, "The body").is_err());
        assert!(check_text("{x}", &[], "The title").unwrap_err().contains("takes no placeholders"));
        assert!(check_text("plain {{braces}}", &[], "The title").is_ok());
    }

    #[test]
    fn accents_and_symbols_pass_through() {
        let r = render_text("Café · {name} – ok", &Values::new().with("name", "Zoë"), A);
        assert_eq!(r.text, "Café · Zoë – ok");
        assert_eq!(used_in("{name} {link} {name}"), vec!["name", "link"]);
    }
}
