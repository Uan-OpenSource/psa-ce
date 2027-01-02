//! Document templates: the words and layout of the invoice, quote and credit note PDFs and of
//! every email. A list on the left, the editor in the middle and the server's preview of the draft,
//! with sample data, on the right. Nothing here changes a figure.

use super::{Settings, head, locked, may_change};
use crate::backend::{Ask, Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, input_box, pick};
use crate::State;
use rune::{Cursor, El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Map, Value, json};

const FIRST: &str = "pdf.invoice";
const GROUPS: [&str; 3] = ["PDF", "Email", "Automation emails"];
/// The preview's width in points.
const PAGE_WIDTH: f32 = 400.0;

#[derive(Deserialize, Clone)]
pub struct Item {
    key: String,
    title: String,
    group: String,
    about: String,
    edited: bool,
    custom: bool,
}

#[derive(Deserialize, Clone)]
pub struct Choice {
    key: String,
    label: String,
}

#[derive(Deserialize)]
pub struct List {
    rows: Vec<Item>,
    layouts: Vec<Choice>,
    table_styles: Vec<Choice>,
    logo_sizes: Vec<Choice>,
    has_logo: bool,
}

#[derive(Deserialize, Clone)]
pub struct Placeholder {
    name: String,
    meaning: String,
    example: String,
    optional: bool,
}

#[derive(Deserialize)]
pub struct FieldView {
    key: String,
    label: String,
    default: String,
    multiline: bool,
    placeholders: Vec<Placeholder>,
}

#[derive(Deserialize)]
pub struct Version {
    id: i64,
    when: String,
    by: String,
    note: String,
}

#[derive(Deserialize)]
pub struct Detail {
    key: String,
    title: String,
    about: String,
    pdf: bool,
    custom: bool,
    content: String,
    edited: bool,
    fields: Vec<FieldView>,
    placeholders: Vec<Placeholder>,
    history: Vec<Version>,
    used_by: Vec<String>,
}

#[derive(Deserialize)]
pub struct Preview {
    error: String,
    subject: String,
    body: String,
    pages: Vec<String>,
    warnings: Vec<String>,
}

struct Mail {
    subject: TextEdit,
    body: TextEdit,
}

struct Pdf {
    layout: String,
    table_style: String,
    show_logo: bool,
    logo_size: String,
    /// One box per field, in the server's order.
    boxes: Vec<TextEdit>,
    texts: Map<String, Value>,
}

enum Draft {
    Mail(Box<Mail>),
    Pdf(Pdf),
}

struct Editor {
    detail: Detail,
    draft: Draft,
    /// The draft as it was read, to say whether anything has changed.
    saved: String,
    rename: TextEdit,
    confirm_reset: bool,
    /// Leave this value out of the preview.
    blank: String,
    /// The subject was the last box used, so a placeholder goes there.
    in_subject: bool,
}

impl Editor {
    fn new(detail: Detail) -> Editor {
        let v: Value = serde_json::from_str(&detail.content).unwrap_or_default();
        let word = |key: &str, or: &str| v[key].as_str().unwrap_or(or).to_string();
        let draft = if detail.pdf {
            let texts = v["texts"].as_object().cloned().unwrap_or_default();
            let boxes = detail.fields.iter().map(|f| TextEdit::new(texts.get(&f.key).and_then(Value::as_str).unwrap_or(&f.default).to_string())).collect();
            Draft::Pdf(Pdf { layout: word("layout", "classic"), table_style: word("table_style", "shaded"), show_logo: v["show_logo"].as_bool().unwrap_or(true), logo_size: word("logo_size", "normal"), boxes, texts })
        } else {
            Draft::Mail(Box::new(Mail { subject: TextEdit::new(word("subject", "")), body: TextEdit::new(word("body", "")) }))
        };
        let rename = TextEdit::new(detail.title.clone());
        let mut e = Editor { detail, draft, saved: String::new(), rename, confirm_reset: false, blank: String::new(), in_subject: false };
        e.saved = e.content();
        e
    }

    /// The draft as the server keeps it.
    fn content(&self) -> String {
        match &self.draft {
            Draft::Mail(m) => json!({ "subject": m.subject.text, "body": m.body.text }).to_string(),
            Draft::Pdf(d) => {
                // A text that is the default is left out, so it follows the default.
                let mut texts = d.texts.clone();
                for (f, b) in self.detail.fields.iter().zip(&d.boxes) {
                    if b.text == f.default {
                        texts.remove(&f.key);
                    } else {
                        texts.insert(f.key.clone(), json!(b.text));
                    }
                }
                json!({ "layout": d.layout, "table_style": d.table_style, "show_logo": d.show_logo, "logo_size": d.logo_size, "texts": texts }).to_string()
            }
        }
    }

    fn placeholders(&self) -> Vec<Placeholder> {
        if !self.detail.pdf {
            return self.detail.placeholders.clone();
        }
        let mut seen: Vec<Placeholder> = Vec::new();
        for p in self.detail.fields.iter().flat_map(|f| &f.placeholders) {
            if !seen.iter().any(|x| x.name == p.name) {
                seen.push(p.clone());
            }
        }
        seen
    }

    fn asks(&self) -> Value {
        let blank: Vec<&String> = (!self.blank.is_empty()).then_some(&self.blank).into_iter().collect();
        json!({ "key": self.detail.key, "content": self.content(), "blank": blank })
    }
}

#[derive(Default)]
pub struct DocTemplates {
    list: Option<List>,
    open: Option<Editor>,
    /// The template last asked for, so a late answer about another is dropped.
    wanted: String,
    preview: Option<Preview>,
    pages: Vec<rune::Pixels>,
    /// What the preview shown, or on its way, was asked with.
    asked: Value,
    /// The PDF preview cannot be drawn, and why.
    no_pages: Option<String>,
    fresh: TextEdit,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

impl DocTemplates {
    fn put(&mut self, detail: Detail) {
        self.wanted = detail.key.clone();
        self.open = Some(Editor::new(detail));
        self.preview = None;
        self.pages = Vec::new();
    }

    fn show(&mut self, preview: Preview) {
        self.no_pages = None;
        self.pages = match preview.pages.iter().map(|svg| rasterize(svg)).collect() {
            Ok(pages) => pages,
            Err(why) => {
                self.no_pages = Some(why);
                Vec::new()
            }
        };
        self.preview = Some(preview);
    }
}

/// The fonts a PDF page is drawn with here: Arial or a face of the same widths.
fn fonts() -> Option<&'static [Vec<u8>; 2]> {
    static FONTS: std::sync::OnceLock<Option<[Vec<u8>; 2]>> = std::sync::OnceLock::new();
    FONTS
        .get_or_init(|| {
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
            let pairs = [
                (format!("{windir}\\Fonts\\arial.ttf"), format!("{windir}\\Fonts\\arialbd.ttf")),
                ("/System/Library/Fonts/Supplemental/Arial.ttf".to_string(), "/System/Library/Fonts/Supplemental/Arial Bold.ttf".to_string()),
                ("/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf".to_string(), "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf".to_string()),
                ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(), "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string()),
            ];
            pairs.iter().find_map(|(a, b)| Some([std::fs::read(a).ok()?, std::fs::read(b).ok()?]))
        })
        .as_ref()
}

fn rasterize(svg: &str) -> Result<rune::Pixels, String> {
    let [plain, bold] = fonts().ok_or("No Arial or similar font was found on this computer to draw the pages with.")?;
    let options = rune::SvgRasterOptions::new(1600).font_bytes(plain.clone()).font_bytes(bold.clone());
    let (w, h, rgba) = rune::svg_rgba_with_options(svg.as_bytes(), &options).map_err(|e| e.to_string())?;
    Ok(rune::Pixels::from_rgba(w, h, rgba))
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("doc_templates", json!({}), |s: &mut Settings, v: List| s.doc_templates.list = Some(v)),
    ]
}

/// Reads the first template; its preview follows.
pub fn opened(s: &mut State) {
    choose(s, FIRST.to_string());
}

/// The preview a scene shows, which in the window arrives by itself.
pub fn scene(page: &mut Settings, ask: &Ask) -> Result<(), String> {
    page.doc_templates.put(ask.get("doc_template", json!({ "key": FIRST }))?);
    let Some(e) = &page.doc_templates.open else { return Ok(()) };
    let asked = e.asks();
    let preview = ask.get("doc_template_preview", asked.clone())?;
    page.doc_templates.asked = asked;
    page.doc_templates.show(preview);
    Ok(())
}

/// Asks for the preview of the draft as it now is. An answer about an older draft is dropped.
fn preview(s: &mut State) {
    let page = &mut s.settings.doc_templates;
    let Some(e) = &page.open else { return };
    let asked = e.asks();
    if asked == page.asked && page.preview.is_some() {
        return;
    }
    page.asked = asked.clone();
    let sent = asked.clone();
    s.ask("doc_template_preview", asked, move |s, v: Preview| {
        if s.settings.doc_templates.asked == sent {
            s.settings.doc_templates.show(v);
        }
    });
}

fn choose(s: &mut State, key: String) {
    s.error = None;
    s.note = None;
    s.menu = None;
    s.settings.doc_templates.wanted = key.clone();
    s.ask("doc_template", json!({ "key": key }), |s, v: Detail| {
        if s.settings.doc_templates.wanted == v.key {
            s.settings.doc_templates.put(v);
            preview(s);
        }
    });
}

/// The open template has been typed over; another one would replace it.
fn changed(s: &State) -> bool {
    s.settings.doc_templates.open.as_ref().is_some_and(|e| e.content() != e.saved || e.rename.text != e.detail.title)
}

fn press(s: &mut State, key: String) {
    let lost = changed(s);
    crate::leave::swap(s, lost, move |s| choose(s, key));
}

/// A new email template is opened when it is made, in place of the one open.
fn press_add(s: &mut State) {
    let lost = changed(s);
    crate::leave::swap(s, lost, add);
}

/// Reads the list and the template `key` again, after a change.
fn read_again(s: &mut State, key: String) {
    s.ask("doc_templates", json!({}), |s, v: List| s.settings.doc_templates.list = Some(v));
    let note = s.note.take();
    choose(s, key);
    s.note = note;
}

/// A change to the open template that answers with what to say.
fn act(s: &mut State, cmd: &'static str, args: Value) {
    let key = s.settings.doc_templates.wanted.clone();
    s.change(cmd, args, move |s, said: Value| {
        s.note = said.as_str().map(str::to_string);
        read_again(s, key);
    });
}

fn submit(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let page = &s.settings.doc_templates;
    let Some(e) = &page.open else { return };
    let content = e.content();
    if content == e.saved || page.preview.as_ref().is_some_and(|p| !p.error.is_empty()) {
        return;
    }
    act(s, "save_doc_template", json!({ "key": e.detail.key, "content": content }));
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let name = s.settings.doc_templates.fresh.text.clone();
    s.change("new_email_template", json!({ "name": name }), |s, key: String| {
        s.settings.doc_templates.fresh = TextEdit::default();
        read_again(s, key);
    });
}

fn rename(s: &mut State) {
    let Some(e) = &s.settings.doc_templates.open else { return };
    let (key, name) = (e.detail.key.clone(), e.rename.text.clone());
    s.change("rename_email_template", json!({ "key": key, "name": name }), move |s, _: Value| read_again(s, key));
}

fn mail_of(s: &mut State) -> Option<&mut Mail> {
    match s.settings.doc_templates.open.as_mut().map(|e| &mut e.draft) {
        Some(Draft::Mail(m)) => Some(m),
        _ => None,
    }
}

fn pdf_of(s: &mut State) -> Option<&mut Pdf> {
    match s.settings.doc_templates.open.as_mut().map(|e| &mut e.draft) {
        Some(Draft::Pdf(d)) => Some(d),
        _ => None,
    }
}

/// A box of the draft, one line or several. The preview follows the typing.
fn draft_box(edit: &TextEdit, key: String, label: &str, lines: usize, p: &Pal, at: impl Fn(&mut State) -> &mut TextEdit + 'static, focus: impl Fn(&mut State) + 'static) -> El {
    let input = text_input(edit, BODY).key(key.clone()).label(label.to_string()).color(p.ink)
        .on_edit(at)
        .on_input_change(|s: &mut State, _: &mut Tx| preview(s))
        .on_focus_change(move |s: &mut State, on: bool, _: &mut Tx| {
            if on {
                focus(s);
            }
        });
    if lines == 1 {
        input_box(input.single_line(), p).key(format!("box-{key}")).w_full()
    } else {
        let input = input.w_full().min_h(18.0 * lines as f32).return_inserts_newline(true);
        col().key(format!("box-{key}")).w_full().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(rune::auto_grow(input, lines, lines.max(14)))
    }
}

fn list_card(s: &State, list: &List, p: &Pal) -> El {
    let page = &s.settings.doc_templates;
    let change = may_change(s);
    let mut out = card("Texts", p).child(t("PDFs and emails.", BODY, p.muted));
    for group in GROUPS {
        let rows: Vec<&Item> = list.rows.iter().filter(|r| r.group == group).collect();
        if rows.is_empty() && group != "Automation emails" {
            continue;
        }
        out = out.child(col().key(format!("group-{group}")).pt(4.0).child(t(group.to_uppercase(), SMALL, p.muted)));
        for r in &rows {
            let on = page.wanted == r.key;
            let ink = if on { p.fill_ink } else { p.ink };
            let key = r.key.clone();
            out = out.child(row().key(format!("tpl-{}", r.key)).w_full().min_h(24.0).px(8.0).gap(6.0).items_center().radius(5.0).fill(if on { p.fill } else { p.panel })
                .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(r.title.clone()).help(r.about.clone())
                .child(cut(r.title.clone(), BODY, ink).w(0.0).grow(1.0).shrink())
                .children((r.edited && !r.custom).then(|| t("edited", SMALL, if on { p.fill_ink } else { p.muted })))
                .on_press(move |s: &mut State| press(s, key.clone())));
        }
        if group == "Automation emails" && rows.is_empty() {
            out = out.child(t("None yet. Automations send these.", BODY, p.muted).key("none").wrap());
        }
        if group == "Automation emails" && change {
            out = out.child(field(&page.fresh, "new-mail", "New email template name", "Name of a new email", p, |s: &mut State| &mut s.settings.doc_templates.fresh, press_add).w_full())
                .child(row().key("add-mail").child(button("add-mail-button", "New email template", false, p).on_press(press_add)));
        }
    }
    out
}

fn mail_form(e: &Editor, m: &Mail, p: &Pal) -> El {
    let key = &e.detail.key;
    let subject = draft_box(&m.subject, format!("subject-{key}"), "Subject", 1, p,
        |s: &mut State| {
            if mail_of(s).is_none() {
                return &mut s.settings.doc_templates.lost;
            }
            &mut mail_of(s).expect("an email").subject
        },
        |s| {
            if let Some(e) = &mut s.settings.doc_templates.open {
                e.in_subject = true;
            }
        });
    let body = draft_box(&m.body, format!("body-{key}"), "Body", 12, p,
        |s: &mut State| {
            if mail_of(s).is_none() {
                return &mut s.settings.doc_templates.lost;
            }
            &mut mail_of(s).expect("an email").body
        },
        |s| {
            if let Some(e) = &mut s.settings.doc_templates.open {
                e.in_subject = false;
            }
        });
    col().key("mail-form").w_full().gap(4.0).child(t("Subject", SMALL, p.muted)).child(subject).child(t("Body", SMALL, p.muted)).child(body)
}

fn pdf_form(s: &State, list: &List, e: &Editor, d: &Pdf, p: &Pal, layer: &mut Vec<El>) -> El {
    let named = |label: &str, control: El| row().key(format!("row-{label}")).w_full().gap(8.0).items_center().child(row().w(100.0).min_w(100.0).child(t(label, SMALL, p.muted))).child(control);
    let mut choice = |id: &str, label: &str, from: &[Choice], current: &str, set: fn(&mut Pdf, String)| {
        let shown = from.iter().find(|c| c.key == current).map_or_else(|| current.to_string(), |c| c.label.clone());
        let options = from.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
        pick(s, layer, id, label, shown, options, p, move |s: &mut State, k: String| {
            if let Some(d) = pdf_of(s) {
                set(d, k);
            }
            preview(s);
        })
    };
    let layout = choice("layout", "Layout", &list.layouts, &d.layout, |d, k| d.layout = k).w(0.0).grow(1.0).shrink();
    let style = choice("table-style", "Table style", &list.table_styles, &d.table_style, |d, k| d.table_style = k).w(0.0).grow(1.0).shrink();
    let size = choice("logo-size", "Logo size", &list.logo_sizes, &d.logo_size, |d, k| d.logo_size = k).w(110.0);
    let show = checkbox("show-logo", "Show the logo", "Show", d.show_logo, p, |s: &mut State| {
        if let Some(d) = pdf_of(s) {
            d.show_logo = !d.show_logo;
        }
        preview(s);
    });
    let mut out = col().key("pdf-form").w_full().gap(6.0)
        .child(named("Layout", layout))
        .child(named("Table headings", style))
        .child(named("Logo", row().gap(8.0).items_center().child(show).child(size)))
        .children((!list.has_logo).then(|| t("No logo yet: Settings, Company.", BODY, p.muted).key("no-logo")));
    for (i, (f, b)) in e.detail.fields.iter().zip(&d.boxes).enumerate() {
        let input = draft_box(b, format!("text-{}-{}", e.detail.key, f.key), &f.label, if f.multiline { 3 } else { 1 }, p,
            move |s: &mut State| {
                if pdf_of(s).is_none_or(|d| i >= d.boxes.len()) {
                    return &mut s.settings.doc_templates.lost;
                }
                &mut pdf_of(s).expect("a PDF").boxes[i]
            },
            |_| {});
        let may_use = f.placeholders.iter().map(|x| format!("{{{}}}", x.name)).collect::<Vec<_>>().join(" ");
        out = out.child(col().key(format!("field-{}", f.key)).w_full().gap(2.0).child(t(f.label.clone(), SMALL, p.muted)).child(input)
            .children((!may_use.is_empty()).then(|| t(format!("May use: {may_use}"), SMALL, p.muted).wrap())));
    }
    out
}

fn placeholders(e: &Editor, change: bool, p: &Pal) -> El {
    let list = e.placeholders();
    if list.is_empty() {
        return t("This text takes no placeholders.", BODY, p.muted).key("no-placeholders");
    }
    let rows = list.into_iter().map(|x| {
        let token = format!("{{{}}}", x.name);
        // In an email, pressing one puts it where the cursor was last.
        let name = if change && !e.detail.pdf {
            let insert = token.clone();
            row().key("chip").h(20.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Insert {token}")).help("Insert at the cursor")
                .child(cut(token, STRONG, p.accent))
                .on_press(move |s: &mut State| {
                    let Some(e) = &mut s.settings.doc_templates.open else { return };
                    let subject = e.in_subject;
                    let Draft::Mail(m) = &mut e.draft else { return };
                    if subject { m.subject.insert(&insert) } else { m.body.insert(&insert) }
                    preview(s);
                })
        } else {
            cut(token, BODY, p.ink)
        };
        let meaning = if x.optional { format!("{} (may be empty)", x.meaning) } else { x.meaning };
        // An example can be one long address: it is cut, with all of it on hover.
        let example = cut(x.example.clone(), BODY, p.muted).help(x.example);
        (x.name, vec![name, t(meaning, BODY, p.ink).wrap(), example])
    }).collect();
    grid(&[("Placeholder", 130.0), ("Meaning", 0.0), ("Example", 110.0)], rows, p)
}

fn editor(s: &State, list: &List, e: &Editor, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.doc_templates;
    let change = may_change(s);
    let d = &e.detail;
    let form = match &e.draft {
        Draft::Mail(m) => mail_form(e, m, p),
        Draft::Pdf(x) => pdf_form(s, list, e, x, p, layer),
    };
    let dirty = e.content() != e.saved;
    let problem = page.preview.as_ref().map(|x| x.error.clone()).filter(|x| !x.is_empty());
    let save = button("save-template", "Save template", true, p).h(28.0).on_press(submit);
    let mut buttons = row().key("buttons").w_full().gap(8.0).items_center().child(locked(save, change && dirty && problem.is_none()));
    if e.confirm_reset {
        let key = d.key.clone();
        buttons = buttons
            .child(button("really-reset", "Really reset to default", true, p).h(28.0).on_press(move |s: &mut State| act(s, "reset_doc_template", json!({ "key": key }))))
            .child(button("keep-it", "Keep it", false, p).h(28.0).on_press(|s: &mut State| {
                if let Some(e) = &mut s.settings.doc_templates.open {
                    e.confirm_reset = false;
                }
            }));
    } else {
        let reset = button("reset-template", "Reset to default", false, p).h(28.0).help("Go back to the text the PSA starts with; the change is kept in the history").on_press(|s: &mut State| {
            if let Some(e) = &mut s.settings.doc_templates.open {
                e.confirm_reset = true;
            }
        });
        buttons = buttons.child(locked(reset, change && d.edited));
    }
    let buttons = buttons.children(dirty.then(|| t("Not saved yet", BODY, p.muted)));
    let own = (d.custom && change).then(|| {
        let key = d.key.clone();
        let name = field(&e.rename, format!("rename-{}", d.key), "Template name", "", p, |s: &mut State| {
            if s.settings.doc_templates.open.is_none() {
                return &mut s.settings.doc_templates.lost;
            }
            &mut s.settings.doc_templates.open.as_mut().expect("open").rename
        }, rename).w(200.0);
        col().key("own").w_full().gap(4.0)
            .child(row().w_full().gap(8.0).items_center().child(name).child(button("rename-mail", "Rename", false, p).h(28.0).on_press(rename))
                .child(button("delete-mail", "Delete template", false, p).h(28.0).on_press(move |s: &mut State| {
                    let key = key.clone();
                    s.change("delete_email_template", json!({ "key": key }), |s, _: Value| read_again(s, FIRST.to_string()));
                })))
            .children((!d.used_by.is_empty()).then(|| t(format!("Sent by: {}", d.used_by.join(", ")), BODY, p.muted).wrap()))
    });
    card(&d.title, p)
        .child(t(d.about.clone(), BODY, p.muted).wrap())
        .child(locked(form, change))
        .children(problem.map(|x| banner(&x, true, p).key("problem")))
        .child(buttons)
        .children(own)
        .child(placeholders(e, change, p))
}

fn preview_card(s: &State, e: &Editor, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.doc_templates;
    let shown = if e.blank.is_empty() { "nothing".to_string() } else { format!("{{{}}}", e.blank) };
    let options = std::iter::once(("nothing".to_string(), String::new())).chain(e.placeholders().into_iter().map(|x| (format!("{{{}}}", x.name), x.name))).collect();
    let blank = pick(s, layer, "leave-out", "Leave a value out", shown, options, p, |s: &mut State, name: String| {
        if let Some(e) = &mut s.settings.doc_templates.open {
            e.blank = name;
        }
        preview(s);
    }).w(160.0);
    let mut out = card("Preview with sample data", p).child(row().key("leave").gap(8.0).items_center().child(t("Leave out", BODY, p.muted)).child(blank));
    let Some(v) = &page.preview else { return out.child(t("Loading…", BODY, p.muted)) };
    if !v.error.is_empty() {
        return out;
    }
    if e.detail.pdf {
        for (i, px) in page.pages.iter().enumerate() {
            let (w, h) = px.size();
            let height = PAGE_WIDTH * h as f32 / w.max(1) as f32;
            out = out.child(col().key(format!("page-{i}")).w(PAGE_WIDTH).h(height).min_h(height).pixels(px).border(1.0, p.line).label(format!("Preview page {}", i + 1)));
        }
        out = out.children(page.no_pages.clone().map(|why| empty(&why, p)));
    } else {
        out = out.child(col().key("mail-preview").w_full().gap(6.0).padding(8.0).radius(5.0).fill(p.bg).border(1.0, p.line)
            .child(t(v.subject.clone(), STRONG, p.ink).wrap())
            .child(t(v.body.clone(), BODY, p.ink).wrap()));
    }
    out.children(v.warnings.iter().enumerate().map(|(i, w)| t(w.clone(), BODY, p.muted).key(format!("warning-{i}")).wrap()))
}

fn history(s: &State, e: &Editor, p: &Pal) -> El {
    let change = may_change(s);
    let out = card("Version history", p);
    if e.detail.history.is_empty() {
        return out.child(t("Never edited: this is the default text.", BODY, p.muted));
    }
    let rows = e.detail.history.iter().enumerate().map(|(i, h)| {
        let id = h.id;
        let restore = if change && i > 0 {
            button(format!("restore-{id}"), "Restore", false, p).on_press(move |s: &mut State| act(s, "restore_doc_template_version", json!({ "versionId": id })))
        } else {
            row().key(format!("current-{id}"))
        };
        let by = if h.by.is_empty() { "the system".to_string() } else { h.by.clone() };
        (format!("version-{id}"), vec![cut(h.when.clone(), BODY, p.ink), cut(by, BODY, p.ink), t(h.note.clone(), BODY, p.ink).wrap(), restore])
    }).collect();
    out.child(grid(&[("When", 130.0), ("Who", 120.0), ("What", 0.0), ("", 70.0)], rows, p))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.doc_templates;
    let out = col().key("doc-templates").w_full().gap(10.0).child(head("Document templates",
        "The words and layout of your invoice, quote and credit note PDFs and of every email the PSA sends. Figures and lines are never templated. Each text may use the placeholders listed with it, written {name}.", p));
    let (Some(list), Some(e)) = (&page.list, &page.open) else { return out.child(t("Loading…", BODY, p.muted)) };
    let middle = col().key("middle").w(0.0).grow(1.0).shrink().gap(10.0).child(editor(s, list, e, p, layer)).child(history(s, e, p));
    out.child(row().key("columns").w_full().gap(10.0).items_start()
        .child(col().key("texts").w(210.0).min_w(210.0).child(list_card(s, list, p)))
        .child(middle)
        .child(col().key("preview").w(PAGE_WIDTH + 22.0).min_w(PAGE_WIDTH + 22.0).child(preview_card(s, e, p, layer))))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.doc_templates;
    !page.fresh.text.trim().is_empty() || changed(s)
}
