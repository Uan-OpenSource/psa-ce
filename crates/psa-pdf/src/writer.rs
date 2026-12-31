//! The PDF writer: US Letter pages, the built-in Helvetica fonts (nothing embedded), text,
//! lines, filled boxes and one picture (the logo). Adapted from nummly-pdf (same author);
//! there is no shared dependency.

pub const PAGE_W: f32 = 612.0;
pub const PAGE_H: f32 = 792.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Font {
    Regular,
    Bold,
}

// Advance widths (1/1000 em) for ASCII 32..=126, from the Adobe Helvetica AFM files.
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278,
    584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944,
    667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500,
    278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const HELV_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333,
    584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944,
    667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556,
    333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// Characters as WinAnsi bytes. Latin-1 letters map directly; a few common
/// punctuation marks are mapped; anything else becomes "?".
fn win_ansi(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c {
            ' '..='~' => c as u8,
            '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201c}' => 0x93,
            '\u{201d}' => 0x94,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{2022}' => 0x95,
            '\u{20ac}' => 0x80,
            '\u{2212}' => b'-',
            _ => b'?',
        })
        .collect()
}

/// The width of a WinAnsi letter outside ASCII: an accented letter is as wide as its plain
/// letter (Helvetica draws them so); a few marks have their own widths (Adobe AFM).
fn latin_width(b: u8, table: &[u16; 95]) -> u32 {
    let base = |c: u8| table[(c - 32) as usize] as u32;
    match b {
        0xC0..=0xC5 => base(b'A'),
        0xC7 => base(b'C'),
        0xC8..=0xCB => base(b'E'),
        0xCC..=0xCF => base(b'I'),
        0xD0 => base(b'D'),
        0xD1 => base(b'N'),
        0xD2..=0xD6 | 0xD8 => base(b'O'),
        0xD9..=0xDC => base(b'U'),
        0xDD => base(b'Y'),
        0xE0..=0xE5 => base(b'a'),
        0xE7 => base(b'c'),
        0xE8..=0xEB => base(b'e'),
        0xEC..=0xEF => 278,
        0xF1 => base(b'n'),
        0xF2..=0xF6 => base(b'o'),
        0xF9..=0xFC => base(b'u'),
        0xFD | 0xFF => base(b'y'),
        0xA1 => 333,
        0xBF => 611,
        0xB0 => 400,
        0xC6 => 1000,
        0xE6 => 889,
        0xDF => 611,
        0x91 | 0x92 => 222,
        0x93 | 0x94 => 333,
        0x95 => 350,
        0x96 => 556,
        0x97 => 1000,
        _ => 556,
    }
}

pub fn text_width(s: &str, font: Font, size: f32) -> f32 {
    let table = if font == Font::Bold { &HELV_BOLD } else { &HELV };
    let units: u32 = win_ansi(s).iter().map(|&b| if (32..=126).contains(&b) { table[(b - 32) as usize] as u32 } else { latin_width(b, table) }).sum();
    units as f32 * size / 1000.0
}

/// Cut text to fit a width, adding "..." when cut.
pub fn fit(s: &str, font: Font, size: f32, width: f32) -> String {
    if text_width(s, font, size) <= width {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && text_width(&format!("{out}..."), font, size) > width {
        out.pop();
    }
    format!("{}...", out.trim_end())
}

/// A picture ready to place in a PDF (a company logo).
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Pixel data as stored in the PDF stream.
    data: Vec<u8>,
    /// "DCTDecode" (JPEG kept as is) or "FlateDecode".
    filter: &'static str,
    color: &'static str,
    /// Transparency as a Flate-compressed 8-bit mask, for PNGs with alpha.
    alpha: Option<Vec<u8>>,
    /// The picture as it was given, for the on-screen preview.
    src: Vec<u8>,
    mime: &'static str,
}

pub const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image {}x{} {} {}", self.width, self.height, self.filter, self.color)
    }
}

impl Image {
    /// Read a JPEG or PNG. Anything else, or a picture too large, is refused in plain words.
    pub fn from_bytes(b: &[u8]) -> Result<Image, String> {
        if b.len() > MAX_LOGO_BYTES {
            return Err("Choose a logo under 2 MB.".to_string());
        }
        if b.starts_with(&[0xFF, 0xD8]) {
            return Self::jpeg(b);
        }
        if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Self::png(b);
        }
        Err("Choose a PNG or JPEG picture for the logo.".to_string())
    }

    fn jpeg(b: &[u8]) -> Result<Image, String> {
        // Find a start-of-frame marker for the size and number of colour channels.
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                i += 1;
                continue;
            }
            let m = b[i + 1];
            if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
                let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
                let color = match b[i + 9] {
                    1 => "DeviceGray",
                    3 => "DeviceRGB",
                    4 => "DeviceCMYK",
                    _ => return Err("That JPEG uses a colour layout PDF cannot show.".to_string()),
                };
                if w == 0 || h == 0 {
                    break;
                }
                return Ok(Image { width: w, height: h, data: b.to_vec(), filter: "DCTDecode", color, alpha: None, src: b.to_vec(), mime: "image/jpeg" });
            }
            if (0xD0..=0xD9).contains(&m) || m == 0x01 {
                i += 2;
            } else {
                i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            }
        }
        Err("That JPEG could not be read.".to_string())
    }

    fn png(b: &[u8]) -> Result<Image, String> {
        let mut dec = png::Decoder::new(std::io::Cursor::new(b));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().map_err(|e| format!("That PNG could not be read: {e}"))?;
        let mut buf = vec![0; r.output_buffer_size().ok_or("That PNG is too large to read.")?];
        let info = r.next_frame(&mut buf).map_err(|e| format!("That PNG could not be read: {e}"))?;
        let px = &buf[..info.buffer_size()];
        let (w, h) = (info.width, info.height);
        let (mut rgb, mut alpha) = (Vec::with_capacity((w * h * 3) as usize), Vec::with_capacity((w * h) as usize));
        let gray = matches!(info.color_type, png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha);
        let stride = match info.color_type {
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            _ => return Err("That PNG uses a colour layout PDF cannot show.".to_string()),
        };
        let has_alpha = stride == 2 || stride == 4;
        for p in px.chunks(stride) {
            if gray {
                rgb.push(p[0]);
            } else {
                rgb.extend_from_slice(&p[..3]);
            }
            if has_alpha {
                alpha.push(p[stride - 1]);
            }
        }
        let z = |d: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(d, 6);
        let opaque = !has_alpha || alpha.iter().all(|&a| a == 255);
        Ok(Image {
            width: w,
            height: h,
            data: z(&rgb),
            filter: "FlateDecode",
            color: if gray { "DeviceGray" } else { "DeviceRGB" },
            alpha: if opaque { None } else { Some(z(&alpha)) },
            src: b.to_vec(),
            mime: "image/png",
        })
    }
}

impl Image {
    /// The size it is drawn at in a box, keeping its shape.
    pub fn fit_size(&self, max_w: f32, max_h: f32) -> (f32, f32) {
        let scale = (max_w / self.width as f32).min(max_h / self.height as f32);
        (self.width as f32 * scale, self.height as f32 * scale)
    }
}

/// What a page holds, kept beside the PDF's own operators so the same page can be drawn on screen
/// (`Page::to_svg`): positions are in points from the top left.
#[derive(Clone)]
enum Shape {
    Text { x: f32, y: f32, s: String, bold: bool, size: f32 },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, grey: f32 },
    Fill { x: f32, y: f32, w: f32, h: f32, grey: f32 },
    Image { x: f32, y: f32, w: f32, h: f32 },
}

#[derive(Default)]
pub struct Page {
    shapes: Vec<Shape>,
    ops: Vec<u8>,
    uses_image: bool,
    /// Landscape (wide tables): the page is PAGE_H wide and PAGE_W tall.
    pub(crate) landscape: bool,
}

impl Page {
    /// A blank landscape page, for tables too wide for portrait.
    pub fn landscape() -> Page {
        Page { landscape: true, ..Page::default() }
    }

    /// The page's height in points (y is measured down from the top).
    fn h(&self) -> f32 {
        if self.landscape {
            PAGE_W
        } else {
            PAGE_H
        }
    }

    fn push(&mut self, s: &str) {
        self.ops.extend_from_slice(s.as_bytes());
    }

    /// Text with its baseline at (x, y), y measured from the TOP of the page.
    pub fn text(&mut self, x: f32, y: f32, s: &str, font: Font, size: f32) {
        let f = if font == Font::Bold { "F2" } else { "F1" };
        self.shapes.push(Shape::Text { x, y, s: s.to_string(), bold: font == Font::Bold, size });
        let top = self.h();
        self.push(&format!("BT /{f} {size:.1} Tf {x:.2} {:.2} Td (", top - y));
        for b in win_ansi(s) {
            match b {
                b'(' | b')' | b'\\' => {
                    self.ops.push(b'\\');
                    self.ops.push(b);
                }
                _ => self.ops.push(b),
            }
        }
        self.push(") Tj ET\n");
    }

    pub fn text_right(&mut self, right: f32, y: f32, s: &str, font: Font, size: f32) {
        self.text(right - text_width(s, font, size), y, s, font, size);
    }

    /// Text centred on `mid`.
    pub fn text_center(&mut self, mid: f32, y: f32, s: &str, font: Font, size: f32) {
        self.text(mid - text_width(s, font, size) / 2.0, y, s, font, size);
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, grey: f32) {
        self.shapes.push(Shape::Line { x1, y1, x2, y2, width, grey });
        let top = self.h();
        self.push(&format!("{grey:.2} G {width:.2} w {x1:.2} {:.2} m {x2:.2} {:.2} l S\n", top - y1, top - y2));
    }

    /// Draw the document's image (the logo) in a box at top-left (x, y), keeping its shape.
    pub fn image(&mut self, img: &Image, x: f32, y: f32, max_w: f32, max_h: f32) -> f32 {
        let scale = (max_w / img.width as f32).min(max_h / img.height as f32);
        let (w, h) = (img.width as f32 * scale, img.height as f32 * scale);
        self.shapes.push(Shape::Image { x, y, w, h });
        let top = self.h();
        self.push(&format!("q {w:.2} 0 0 {h:.2} {x:.2} {:.2} cm /Im1 Do Q\n", top - y - h));
        self.uses_image = true;
        w
    }

    /// Filled box, top-left at (x, y).
    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, grey: f32) {
        self.shapes.push(Shape::Fill { x, y, w, h, grey });
        let top = self.h();
        self.push(&format!("{grey:.2} g {x:.2} {:.2} {w:.2} {h:.2} re f 0 g\n", top - y - h));
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

impl Page {
    /// The page as an SVG picture (for the template preview): the same text, lines, boxes and
    /// logo at the same places as in the PDF.
    pub fn to_svg(&self, image: Option<&Image>) -> String {
        let (w, h) = if self.landscape { (PAGE_H, PAGE_W) } else { (PAGE_W, PAGE_H) };
        let mut o = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>");
        for sh in &self.shapes {
            match sh {
                Shape::Text { x, y, s, bold, size } => {
                    o.push_str(&format!(
                        "<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"{size:.1}\" fill=\"#000\"{} xml:space=\"preserve\">{}</text>",
                        if *bold { " font-weight=\"bold\"" } else { "" },
                        xml(s)
                    ));
                }
                Shape::Line { x1, y1, x2, y2, width, grey } => {
                    let g = (grey * 255.0).round() as u8;
                    o.push_str(&format!("<line x1=\"{x1:.2}\" y1=\"{y1:.2}\" x2=\"{x2:.2}\" y2=\"{y2:.2}\" stroke=\"rgb({g},{g},{g})\" stroke-width=\"{width:.2}\"/>"));
                }
                Shape::Fill { x, y, w, h, grey } => {
                    let g = (grey * 255.0).round() as u8;
                    o.push_str(&format!("<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"rgb({g},{g},{g})\"/>"));
                }
                Shape::Image { x, y, w, h } => {
                    if let Some(img) = image {
                        o.push_str(&format!("<image x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" href=\"data:{};base64,{}\"/>", img.mime, b64(&img.src)));
                    }
                }
            }
        }
        o.push_str("</svg>");
        o
    }
}

/// Assemble pages into a complete PDF file.
pub fn document(pages: Vec<Page>, title: &str) -> Vec<u8> {
    document_with(pages, title, None)
}

/// Assemble pages, with an optional image every page may place as /Im1.
pub fn document_with(pages: Vec<Page>, title: &str, image: Option<&Image>) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = vec![];
    let n = pages.len();
    // Object numbers: 1 catalog, 2 pages, 3 font regular, 4 font bold, 5 info, 6 image, 7 its mask,
    // then (page, content) pairs.
    let page_obj = |i: usize| 8 + i * 2;
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: Vec<u8>| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    obj(&mut out, &mut offsets, format!("<< /Type /Pages /Count {n} /Kids [{}] >>", kids.join(" ")).into_bytes());
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let mut info = b"<< /Producer (Uan PSA) /Title (".to_vec();
    for b in win_ansi(title) {
        if matches!(b, b'(' | b')' | b'\\') {
            info.push(b'\\');
        }
        info.push(b);
    }
    info.extend_from_slice(b") >>");
    obj(&mut out, &mut offsets, info);
    // Objects 6 and 7 always exist so numbering stays fixed; they are tiny when unused.
    match image {
        Some(img) => {
            let mask = if img.alpha.is_some() { " /SMask 7 0 R" } else { "" };
            let mut body = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{} /BitsPerComponent 8 /Filter /{}{mask} /Length {} >>\nstream\n",
                img.width,
                img.height,
                img.color,
                img.filter,
                img.data.len()
            )
            .into_bytes();
            body.extend_from_slice(&img.data);
            body.extend_from_slice(b"\nendstream");
            obj(&mut out, &mut offsets, body);
            let a = img.alpha.clone().unwrap_or_default();
            let mut body = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                img.width,
                img.height,
                a.len()
            )
            .into_bytes();
            body.extend(a);
            body.extend_from_slice(b"\nendstream");
            obj(&mut out, &mut offsets, body);
        }
        None => {
            obj(&mut out, &mut offsets, b"null".to_vec());
            obj(&mut out, &mut offsets, b"null".to_vec());
        }
    }
    for (i, p) in pages.into_iter().enumerate() {
        let xobj = if p.uses_image && image.is_some() { " /XObject << /Im1 6 0 R >>" } else { "" };
        let (w, h) = if p.landscape { (PAGE_H, PAGE_W) } else { (PAGE_W, PAGE_H) };
        obj(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >>{xobj} >> /Contents {} 0 R >>",
                page_obj(i) + 1
            )
            .into_bytes(),
        );
        let mut body = format!("<< /Length {} >>\nstream\n", p.ops.len()).into_bytes();
        body.extend(p.ops);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, &mut offsets, body);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    fn png_of(color: png::ColorType, depth: png::BitDepth, palette: Option<(&[u8], &[u8])>, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 1);
            enc.set_color(color);
            enc.set_depth(depth);
            if let Some((plte, trns)) = palette {
                enc.set_palette(plte.to_vec());
                enc.set_trns(trns.to_vec());
            }
            enc.write_header().unwrap().write_image_data(pixels).unwrap();
        }
        out
    }

    /// Every kind of PNG a logo can be: the colours and the transparency the PDF gets.
    #[test]
    fn png_pixels_and_transparency_reach_the_pdf() {
        use png::{BitDepth::*, ColorType::*};
        let inflate = |d: &[u8]| miniz_oxide::inflate::decompress_to_vec_zlib(d).unwrap();
        type Case<'a> = (Vec<u8>, &'a str, &'a [u8], Option<&'a [u8]>);
        let cases: [Case; 6] = [
            (png_of(Rgba, Eight, None, &[1, 2, 3, 0, 4, 5, 6, 255]), "DeviceRGB", &[1, 2, 3, 4, 5, 6], Some(&[0, 255])),
            (png_of(Rgba, Eight, None, &[1, 2, 3, 255, 4, 5, 6, 255]), "DeviceRGB", &[1, 2, 3, 4, 5, 6], None),
            (png_of(Grayscale, Eight, None, &[7, 9]), "DeviceGray", &[7, 9], None),
            (png_of(GrayscaleAlpha, Eight, None, &[7, 100, 9, 200]), "DeviceGray", &[7, 9], Some(&[100, 200])),
            (png_of(Indexed, Eight, Some((&[10, 11, 12, 20, 21, 22], &[128])), &[1, 0]), "DeviceRGB", &[20, 21, 22, 10, 11, 12], Some(&[255, 128])),
            (png_of(Rgb, Sixteen, None, &[1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0]), "DeviceRGB", &[1, 2, 3, 4, 5, 6], None),
        ];
        for (i, (file, color, pixels, alpha)) in cases.into_iter().enumerate() {
            let image = Image::from_bytes(&file).unwrap();
            assert_eq!((image.width, image.height, image.filter, image.color), (2, 1, "FlateDecode", color), "case {i}");
            assert_eq!(inflate(&image.data), pixels, "case {i}");
            assert_eq!(image.alpha.as_deref().map(inflate).as_deref(), alpha, "case {i}");
        }
        let whole = png_of(Rgb, Eight, None, &[1, 2, 3, 4, 5, 6]);
        assert!(Image::from_bytes(&whole[..whole.len() / 2]).unwrap_err().starts_with("That PNG could not be read"));
    }
}
