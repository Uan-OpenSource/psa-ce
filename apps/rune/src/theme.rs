//! Uan Dark and Uan Light, and the few pieces every screen is built from.

use rune::tok::Family;
use rune::{Color, Cursor, El, TextStyle, col, row, text};

pub struct Pal {
    pub bg: Color,
    pub panel: Color,
    pub sunk: Color,
    pub sel: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub fill: Color,
    pub fill_ink: Color,
    pub blue_soft: Color,
    pub blue: Color,
    pub bad: Color,
    pub bad_soft: Color,
    pub good: Color,
    pub good_soft: Color,
    pub warn_soft: Color,
    pub light: bool,
}

fn c(rgb: u32) -> Color {
    Color::srgb(rgb)
}

/// The theme a person keeps on the server, as this window draws it. Plain "light" and "dark" (the
/// server's other two) are drawn as Uan Light and Uan Dark. Returns (follow the system, light).
pub fn chosen(theme: Option<&str>) -> (bool, bool) {
    match theme {
        Some("system") => (true, false),
        Some("light" | "uan-light") => (false, true),
        _ => (false, false),
    }
}

pub fn pal(light: bool) -> Pal {
    if light {
        Pal { bg: c(0xf7f7f4), panel: c(0xffffff), sunk: c(0xecede7), sel: c(0xe6f2c4), ink: c(0x14171c), muted: c(0x565d67), line: c(0xd6d8d0), accent: c(0x3f5a00),
            fill: c(0x3f5a00), fill_ink: c(0xffffff), blue_soft: c(0xdde9f6), blue: c(0x1f4f7d), bad: c(0x9d2c23), bad_soft: c(0xf7e0de),
            good: c(0x22663a), good_soft: c(0xdcefe0), warn_soft: c(0xf8edcb), light }
    } else {
        Pal { bg: c(0x14171c), panel: c(0x1b1f26), sunk: c(0x22272f), sel: c(0x38431f), ink: c(0xe9eae6), muted: c(0xa9aeb6), line: c(0x313640), accent: c(0xa6d230),
            fill: c(0xa6d230), fill_ink: c(0x14171c), blue_soft: c(0x223449), blue: c(0x77aadd), bad: c(0xec928a), bad_soft: c(0x382427),
            good: c(0x82d19a), good_soft: c(0x1f3628), warn_soft: c(0x37301c), light }
    }
}

const fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named("Inter"))
}
pub const BODY: TextStyle = font(13.0, 400.0);
pub const STRONG: TextStyle = font(13.0, 600.0);
pub const SMALL: TextStyle = font(11.0, 700.0);
pub const TITLE: TextStyle = font(18.0, 700.0);

pub fn t(s: impl Into<String>, f: TextStyle, color: Color) -> El {
    text(s.into()).font(f).color(color)
}

/// One line that ends in an ellipsis when it does not fit.
pub fn cut(s: impl Into<String>, f: TextStyle, color: Color) -> El {
    t(s, f, color).truncate()
}

/// A button. `on` is the chosen one of a set, or the main action.
pub fn button(key: impl Into<String>, label: &str, on: bool, p: &Pal) -> El {
    let key = key.into();
    let (bg, fg) = if on { (p.fill, p.fill_ink) } else { (p.panel, p.ink) };
    row().key(key).h(26.0).px(10.0).center().radius(5.0).fill(bg).border(1.0, if on { p.fill } else { p.line })
        .hover(p.ink.alpha(0.08)).press(p.ink.alpha(0.16)).cursor(Cursor::Pointer).focusable(true).role("button").label(label.to_string())
        .child(t(label, if on { STRONG } else { BODY }, fg))
}

/// A sentence about what went wrong, or what was done.
pub fn banner(text: &str, bad: bool, p: &Pal) -> El {
    col().key(if bad { "banner-bad" } else { "banner-note" }).w_full().px(10.0).py(6.0).radius(5.0).fill(if bad { p.bad_soft } else { p.sel }).child(t(text, BODY, if bad { p.bad } else { p.ink }).wrap())
}

/// The colour of a status or priority, by the name the company picked in Settings.
pub fn chip_colour(name: &str, p: &Pal) -> Color {
    let (dark, light) = match name {
        "blue" => (0x8ab8e8, 0x1d5288),
        "green" => (0x82d19a, 0x22663a),
        "amber" => (0xe8bd6a, 0x855500),
        "red" => (0xf09a92, 0x9d2c23),
        "purple" => (0xc3a8ee, 0x5a3b99),
        "teal" => (0x74cfc9, 0x14625f),
        "pink" => (0xeea0c4, 0x93285d),
        _ => (0xb6bbc3, 0x4c535d),
    };
    c(if p.light { light } else { dark })
}
