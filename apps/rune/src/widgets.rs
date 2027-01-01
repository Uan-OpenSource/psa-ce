//! The controls more than one screen uses: a drop-down, a text box, a titled card and a table.

use crate::State;
use crate::theme::*;
use rune::{Align, Cursor, El, ScrollSpec, Side, TextEdit, Tx, col, row, text_input};

/// The frame around a text field.
pub fn input_box(input: El, p: &Pal) -> El {
    row().h(28.0).px(8.0).items_center().radius(5.0).fill(p.bg).border(1.0, p.line).child(input.w(0.0).grow(1.0).shrink())
}

/// A one-line text field in its frame. `at` finds what it edits; Enter runs `submit`.
/// Hands a box's contents on to the box rebuilt from a fresh reading. A `TextEdit` holds whether
/// its box has the cursor, so a new one put in its place would throw the cursor out. The same words
/// keep the old one, caret and all.
pub fn carry(old: &TextEdit, new: &mut TextEdit) {
    if old.text == new.text {
        *new = old.clone();
    } else {
        new.focused = old.focused;
    }
}

pub fn field(edit: &TextEdit, key: impl Into<String>, label: &str, hint: &str, p: &Pal, at: impl Fn(&mut State) -> &mut TextEdit + 'static, submit: fn(&mut State)) -> El {
    let key = key.into();
    let input = text_input(edit, BODY).key(key.clone()).label(label.to_string()).color(p.ink).placeholder(hint.to_string(), p.muted).single_line()
        .on_edit(at)
        .on_submit(move |s: &mut State, _: &mut Tx| submit(s));
    input_box(input, p).key(format!("box-{key}"))
}

/// A day typed as 2027-01-31. Enter, or leaving the box, runs `apply`.
pub fn date_box(edit: &TextEdit, key: &'static str, label: &str, p: &Pal, at: fn(&mut State) -> &mut TextEdit, apply: fn(&mut State)) -> El {
    let input = text_input(edit, BODY).key(key).label(label.to_string()).color(p.ink).placeholder("2027-01-31".to_string(), p.muted).single_line()
        .on_edit(at)
        .on_submit(move |s: &mut State, _: &mut Tx| apply(s))
        .on_focus_lost(move |s: &mut State, _: &mut Tx| apply(s));
    row().key(format!("date-{key}")).gap(6.0).items_center().child(t(label, SMALL, p.muted)).child(input_box(input, p).w(104.0))
        .child(crate::picker::button_for(key, &edit.text, "", p, at, apply))
}

/// The list of a screen's parts down its left edge.
pub fn subnav(title: &str, p: &Pal) -> El {
    col().key("subnav").w(190.0).min_w(190.0).h_full().padding(8.0).gap(2.0).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(row().px(8.0).h(20.0).items_center().child(t(title, SMALL, p.muted)))
}

pub fn subnav_item(label: &str, on: bool, p: &Pal, choose: impl Fn(&mut State) + 'static) -> El {
    row().key(format!("part-{label}")).w_full().h(28.0).px(8.0).items_center().radius(5.0).fill(if on { p.fill } else { p.bg })
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(label.to_string())
        .child(t(label, BODY, if on { p.fill_ink } else { p.ink }))
        .on_press(choose)
}

/// A titled box.
pub fn card(title: &str, p: &Pal) -> El {
    col().key(format!("card-{title}")).w_full().padding(10.0).gap(6.0).radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(row().key("card-head").w_full().gap(8.0).items_center().child(t(title, STRONG, p.ink)))
}

/// What a card says when there is nothing in it.
pub fn empty(text: &str, p: &Pal) -> El {
    t(text, BODY, p.muted).key("empty").wrap()
}

/// A drop-down: a button showing the chosen value, and while it is open a list added to `layer`,
/// which the frame draws over everything. `choose` gets the picked value.
#[allow(clippy::too_many_arguments)]
pub fn pick<V: Clone + 'static>(
    s: &State,
    layer: &mut Vec<El>,
    id: impl Into<String>,
    label: &str,
    current: String,
    options: Vec<(String, V)>,
    p: &Pal,
    choose: impl Fn(&mut State, V) + Clone + 'static,
) -> El {
    let id = id.into();
    let key = format!("pick-{id}");
    let open = s.menu.as_ref() == Some(&id);
    let trigger = row().key(key.clone()).h(28.0).px(8.0).gap(6.0).items_center().radius(5.0).fill(p.panel).border(1.0, p.line)
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{label}: {current}"))
        .child(row().w(0.0).grow(1.0).shrink().child(cut(current, BODY, p.ink)))
        .child(t("▾", BODY, p.muted))
        .on_press(move |s: &mut State| s.menu = if s.menu.as_ref() == Some(&id) { None } else { Some(id.clone()) });
    if open {
        layer.push(row().key("menu-backdrop").absolute(0.0, 0.0).w_full().h_full().on_press(|s: &mut State| s.menu = None));
        let rows = options.into_iter().enumerate().map(|(i, (text, value))| {
            let choose = choose.clone();
            row().key(format!("opt-{i}")).w_full().h(26.0).min_h(26.0).px(10.0).items_center().radius(4.0).hover_fill(p.sel)
                .cursor(Cursor::Pointer).focusable(true).role("button").label(text.clone())
                .child(cut(text, BODY, p.ink))
                .on_press(move |s: &mut State| {
                    s.menu = None;
                    choose(s, value.clone());
                })
        });
        layer.push(
            col().key("menu").anchored_fit(key, Side::Bottom, Align::Start, 2.0).w(240.0).max_h(340.0).padding(4.0).radius(6.0)
                .fill(p.panel).border(1.0, p.line).on_escape(|s: &mut State, _| s.menu = None)
                .child(col().min_h(0.0).shrink().w_full().scroll(ScrollSpec::default()).children(rows)),
        );
    }
    trigger
}

/// One cell of a table: as wide as given (0 takes what is left). A column, so that long words
/// wrap inside their width.
fn cell(width: f32, e: El) -> El {
    if width == 0.0 { col().w(0.0).grow(1.0).shrink().child(e) } else { col().w(width).min_w(width).child(e) }
}

/// Columns, each as wide as given, under their names. A table with no names has no heading row.
/// Each row comes with its key.
pub fn grid(columns: &[(&str, f32)], rows: Vec<(String, Vec<El>)>, p: &Pal) -> El {
    let line = || row().w_full().min_h(24.0).py(2.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line);
    let head = columns.iter().any(|c| !c.0.is_empty()).then(|| {
        columns.iter().fold(line().key("head"), |out, (name, w)| {
            // A name starting with ">" heads a column of amounts.
            let head = match name.strip_prefix('>') {
                Some(name) => right(t(name, SMALL, p.muted)),
                None => cut(*name, SMALL, p.muted),
            };
            out.child(cell(*w, head))
        })
    });
    let body = rows.into_iter().map(|(key, cells)| columns.iter().zip(cells).fold(line().key(key), |out, ((_, w), e)| out.child(cell(*w, e))));
    col().key("table").w_full().children(head).children(body)
}

/// A table of words.
pub fn table(columns: &[(&str, f32)], rows: Vec<Vec<String>>, p: &Pal) -> El {
    let rows = rows.into_iter().enumerate().map(|(i, words)| (format!("row-{i}"), words.into_iter().map(|w| t(w, BODY, p.ink).wrap()).collect())).collect();
    grid(columns, rows, p)
}

/// Its content against the right edge, for amounts.
pub fn right(e: El) -> El {
    row().w_full().justify_end().child(e)
}

/// A box to tick, with its words. `toggle` runs when it is pressed.
pub fn checkbox(key: impl Into<String>, label: &str, shown: &str, on: bool, p: &Pal, toggle: impl Fn(&mut State) + 'static) -> El {
    let mark = row().w(16.0).min_w(16.0).h(16.0).center().radius(4.0).fill(if on { p.fill } else { p.bg }).border(1.0, if on { p.fill } else { p.line })
        .child(t(if on { "✓" } else { "" }, SMALL, p.fill_ink));
    row().key(key.into()).h(24.0).gap(6.0).items_center().cursor(Cursor::Pointer).focusable(true).role("checkbox").label(label.to_string()).checked(on)
        .child(mark)
        .children((!shown.is_empty()).then(|| t(shown, BODY, p.ink)))
        .on_press(toggle)
}
