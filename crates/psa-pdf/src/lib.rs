//! Printed PSA documents as PDF (#20). The writer (`writer.rs`) is adapted from nummly-pdf;
//! the invoice layout is this crate's own. Depends only on the core: the shell reads the
//! invoice and logo from the store and hands them here.

mod writer;
mod style;
mod invoice;
pub use invoice::*;
mod credit;
pub use credit::*;
mod sample;
pub use sample::*;
mod report;
pub use report::report_pdf;
mod quote;
pub use quote::{quote_doc, quote_file_name, quote_pdf, quote_pdf_styled, QuoteParties};
pub use writer::*;
pub use writer::Page;

use psa_core::*;
use std::collections::HashMap;
pub(crate) use psa_core::templates::Values;

/// Lines of text as they would wrap within a width (words kept whole where they fit).
pub fn wrap(s: &str, font: Font, size: f32, width: f32) -> Vec<String> {
    let mut out = vec![];
    for para in s.lines() {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if text_width(&next, font, size) <= width || line.is_empty() {
                line = next;
            } else {
                out.push(std::mem::take(&mut line));
                line = word.to_string();
            }
        }
        out.push(fit(&line, font, size, width));
    }
    out
}

pub(crate) fn long_date(s: &Option<String>) -> String {
    s.as_deref().and_then(|x| parse_date(x).ok()).map(fmt_date_long).unwrap_or_default()
}

/// A document laid out: its pages, ready to be written as a PDF or drawn as pictures.
pub struct Doc {
    pages: Vec<Page>,
    title: String,
    logo: Option<Image>,
}

impl Doc {
    pub fn pdf(self) -> Vec<u8> {
        document_with(self.pages, &self.title, self.logo.as_ref())
    }
    /// Each page as an SVG picture (the template preview).
    pub fn svg_pages(&self) -> Vec<String> {
        self.pages.iter().map(|p| p.to_svg(self.logo.as_ref())).collect()
    }
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

#[cfg(test)]
mod tests;
