//! Satisfaction surveys (#42). Rules (each tested here or in the store):
//!
//! 1. Surveys are switched on in Settings > Email (off until then). When a ticket is first moved
//!    to Resolved (directly, or by Resolve and close), its contact gets one email asking for a
//!    rating from 1 to 5 — when the contact has an email address, email is set up, and that
//!    contact was not asked within the throttle (default once per 14 days, 1 to 365). A ticket is
//!    surveyed at most once, even if reopened and resolved again.
//! 2. The email holds five mailto links, one per score, each addressed to our reply address
//!    (the mail settings' Reply-To, else the From address, which email intake (#23) reads) with
//!    the subject "Rating N [T-004821]". No web link: answering works with any mail program and
//!    needs no server reachable from outside.
//! 3. Email intake recognises a reply whose subject holds "Rating N" (1 to 5) and the ticket
//!    reference, from a contact of that ticket's client: the rating is recorded against the
//!    ticket's survey with the message body (quoted text removed) as an optional comment. Only
//!    the first answer counts; later ones are logged and ignored. Such a message never becomes a
//!    ticket or a reply note.
//! 4. A score at or under the low-score line (default 2) opens a follow-up ticket for the same
//!    client, assigned to the board manager of the rated ticket's board (#30), linked to the
//!    rated ticket, and quoting the comment.
//! 5. Reports > Satisfaction: surveys sent in the range, answers, the response rate, the average
//!    score and low scores, by tech (the rated ticket's assignee), by board and by client.

use crate::reports::{fig, table};
use crate::{report_period, ReportKind, ReportView, RepTicket};
use crate::templates::{compose_survey, default_mail, MailTemplateKind};
use crate::{find_reference, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveySettings {
    pub enabled: bool,
    /// A contact is asked at most once in this many days.
    pub throttle_days: i64,
    /// A score at or under this opens a follow-up (1 to 4).
    pub low_score: i64,
}

impl Default for SurveySettings {
    fn default() -> Self {
        SurveySettings { enabled: false, throttle_days: 14, low_score: 2 }
    }
}

pub fn validate_survey_settings(s: &SurveySettings) -> Result<(), String> {
    if !(1..=365).contains(&s.throttle_days) {
        return Err("Ask a contact at most once in 1 to 365 days.".into());
    }
    if !(1..=4).contains(&s.low_score) {
        return Err("The low-score line is 1 to 4.".into());
    }
    Ok(())
}

/// May this contact be asked now, given when they were last asked?
pub fn may_survey(last_asked: Option<Ts>, now: Ts, throttle_days: i64) -> bool {
    last_asked.is_none_or(|t| now - t >= throttle_days * 86_400)
}

pub const SCORE_WORDS: [&str; 5] = ["Very poor", "Poor", "OK", "Good", "Excellent"];

/// "Rating 4 [T-004821]".
pub fn survey_subject(rating: i64, reference: &str) -> String {
    format!("Rating {rating} [{reference}]")
}

/// A mailto link's subject, percent-encoded.
fn mailto(addr: &str, subject: &str) -> String {
    let mut enc = String::new();
    for b in subject.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => enc.push(b as char),
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    format!("mailto:{addr}?subject={enc}")
}

/// The survey email: subject and plain-text body with five mailto links.
pub fn survey_mail(company: &str, contact: &str, reference: &str, title: &str, reply_to: &str) -> (String, String) {
    let r = compose_survey(&default_mail(MailTemplateKind::Survey), company, contact, reference, title, reply_to);
    (r.subject, r.body)
}

/// The five score links, highest first, one per line (the survey template's `{score_links}`).
pub fn survey_score_links(reply_to: &str, reference: &str) -> String {
    let mut out = String::new();
    for n in (1..=5).rev() {
        out.push_str(&format!("{n} - {}: {}\n", SCORE_WORDS[(n - 1) as usize], mailto(reply_to, &survey_subject(n, reference))));
    }
    out
}

/// A rating reply's (score, ticket number) from its subject: "Re: Rating 4 [T-004821]".
pub fn parse_rating_subject(subject: &str, prefix: &str) -> Option<(i64, i64)> {
    let lower = subject.to_ascii_lowercase();
    let at = lower.find("rating")?;
    let rest = subject[at + 6..].trim_start_matches([' ', ':', '\t']);
    let digit = rest.chars().next()?.to_digit(10)? as i64;
    if !(1..=5).contains(&digit) || rest.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = find_reference(subject, prefix)?;
    Some((digit, n))
}

/// The comment kept with a rating: the body without quoted text, at most 2000 characters.
pub fn survey_comment(text: &str) -> String {
    let t = crate::strip_quoted(text);
    let t = t.trim();
    t.chars().take(2000).collect()
}

/// The follow-up ticket's title for a low score.
pub fn follow_up_title(rating: i64, reference: &str, title: &str) -> String {
    let s = format!("Low rating {rating}/5 on {reference}: {title}");
    s.chars().take(crate::TITLE_MAX).collect()
}

// ---------------------------------------------------------------- the report

/// One survey sent in the range.
#[derive(Debug, Clone, PartialEq)]
pub struct RepSurvey {
    pub ticket: RepTicket,
    pub contact: String,
    pub sent_at: Ts,
    pub rating: Option<i64>,
    pub comment: String,
}

/// "4.3" (one decimal, half up) or "-" with nothing to average.
pub fn average_text(sum: i64, n: i64) -> String {
    if n == 0 {
        return "\u{2013}".into();
    }
    let tenths = (sum * 20 + n) / (n * 2);
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Whole percent, half up.
fn pct(a: i64, b: i64) -> String {
    if b == 0 {
        "\u{2013}".into()
    } else {
        format!("{}%", (a * 200 + b) / (b * 2))
    }
}

pub fn satisfaction_view(rows: &[RepSurvey], low_score: i64, from: NaiveDate, to: NaiveDate, when: &dyn Fn(Ts) -> String) -> ReportView {
    let answered: Vec<&RepSurvey> = rows.iter().filter(|r| r.rating.is_some()).collect();
    let sum: i64 = answered.iter().filter_map(|r| r.rating).sum();
    let low = answered.iter().filter(|r| r.rating.unwrap_or(5) <= low_score).count() as i64;
    let group = |id: &str, title: &str, col: &str, key: &dyn Fn(&RepSurvey) -> String| {
        let mut m: BTreeMap<String, (i64, i64, i64, i64)> = BTreeMap::new();
        for r in rows {
            let e = m.entry(key(r)).or_default();
            e.0 += 1;
            if let Some(x) = r.rating {
                e.1 += 1;
                e.2 += x;
                if x <= low_score {
                    e.3 += 1;
                }
            }
        }
        let mut v: Vec<(String, (i64, i64, i64, i64))> = m.into_iter().collect();
        v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        table(
            id,
            title,
            &[(col, false), ("Sent", true), ("Answered", true), ("Average", true), ("Low", true)],
            v.into_iter().map(|(name, (s, a, total, l))| vec![name, s.to_string(), a.to_string(), average_text(total, a), l.to_string()]).collect(),
            Some(vec!["Total".into(), rows.len().to_string(), answered.len().to_string(), average_text(sum, answered.len() as i64), low.to_string()]),
        )
    };
    let list = answered
        .iter()
        .map(|r| vec![r.ticket.reference.clone(), r.ticket.title.clone(), r.ticket.client.clone(), r.ticket.tech.clone(), r.contact.clone(), r.rating.unwrap_or(0).to_string(), r.comment.clone(), when(r.sent_at)])
        .collect();
    ReportView {
        kind: ReportKind::Satisfaction,
        title: "Satisfaction".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("sent", "Surveys sent", rows.len().to_string()),
            fig("answered", "Answered", answered.len().to_string()),
            fig("rate", "Response rate", pct(answered.len() as i64, rows.len() as i64)),
            fig("average", "Average score", average_text(sum, answered.len() as i64)),
            fig("low", "Low scores", low.to_string()),
        ],
        tables: vec![
            group("by_tech", "By tech", "Tech", &|r| r.ticket.tech.clone()),
            group("by_board", "By board", "Board", &|r| r.ticket.board.clone()),
            group("by_client", "By client", "Client", &|r| r.ticket.client.clone()),
            table("tickets", "Answers", &[("Ticket", false), ("Title", false), ("Client", false), ("Tech", false), ("Contact", false), ("Score", true), ("Comment", false), ("Sent", false)], list, None),
        ],
        notes: vec![
            "Surveys sent in the range, with the answers they have now. Scores are 1 (very poor) to 5 (excellent).".into(),
            format!("Low: a score of {low_score} or under, which opens a follow-up for the board's manager. Tech is who the rated ticket is assigned to now."),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatusKind;

    #[test]
    fn subjects_are_made_and_read_back() {
        assert_eq!(survey_subject(4, "T-004821"), "Rating 4 [T-004821]");
        assert_eq!(parse_rating_subject("Rating 4 [T-004821]", "T-"), Some((4, 4821)));
        assert_eq!(parse_rating_subject("RE: rating: 1 [T-004821]", "T-"), Some((1, 4821)));
        assert_eq!(parse_rating_subject("Rating 6 [T-004821]", "T-"), None);
        assert_eq!(parse_rating_subject("Rating 45 [T-004821]", "T-"), None);
        assert_eq!(parse_rating_subject("Rating 4", "T-"), None, "no ticket");
        assert_eq!(parse_rating_subject("Printer [T-004821]", "T-"), None);
    }

    #[test]
    fn the_email_has_five_mailto_links_with_encoded_subjects() {
        let (s, b) = survey_mail("Example IT", "Pat Lee", "T-004821", "Printer offline", "help@example.com");
        assert_eq!(s, "How did we do on T-004821?");
        assert!(b.starts_with("Hello Pat,"));
        assert!(b.contains("5 - Excellent: mailto:help@example.com?subject=Rating%205%20%5BT-004821%5D\n"), "{b}");
        assert!(b.contains("1 - Very poor: mailto:help@example.com?subject=Rating%201%20%5BT-004821%5D\n"));
        assert_eq!(b.matches("mailto:").count(), 5);
    }

    #[test]
    fn the_throttle_and_the_settings() {
        assert!(may_survey(None, 1000, 14));
        assert!(!may_survey(Some(0), 13 * 86_400, 14));
        assert!(may_survey(Some(0), 14 * 86_400, 14));
        assert!(validate_survey_settings(&SurveySettings::default()).is_ok());
        assert!(validate_survey_settings(&SurveySettings { throttle_days: 0, ..Default::default() }).is_err());
        assert!(validate_survey_settings(&SurveySettings { low_score: 5, ..Default::default() }).is_err());
        assert_eq!(survey_comment("Quick and friendly, thanks!\n\nOn Mon, Pat wrote:\n> old"), "Quick and friendly, thanks!");
    }

    #[test]
    fn the_report_counts_answers_averages_and_lows() {
        let t = |tech: &str, board: &str| RepTicket { id: 1, reference: "T-1".into(), title: "x".into(), client: "Acme".into(), board: board.into(), tech: tech.into(), priority_id: 2, priority: "Normal".into(), status: "Resolved".into(), kind: StatusKind::Resolved, created_at: 0 };
        let r = |tech, board, rating| RepSurvey { ticket: t(tech, board), contact: "Pat".into(), sent_at: 0, rating, comment: String::new() };
        let rows = vec![r("Robin", "Help desk", Some(5)), r("Robin", "Help desk", Some(4)), r("Jamie", "Projects", Some(2)), r("Jamie", "Help desk", None)];
        let d = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let v = satisfaction_view(&rows, 2, d("2026-12-01"), d("2026-12-31"), &|_| String::new());
        let f = |id: &str| v.figures.iter().find(|x| x.id == id).unwrap().value.clone();
        assert_eq!((f("sent"), f("answered"), f("rate"), f("average"), f("low")), ("4".into(), "3".into(), "75%".into(), "3.7".into(), "1".into()));
        let tech = &v.tables[0];
        assert_eq!(tech.rows[0], vec!["Robin", "2", "2", "4.5", "0"]);
        assert_eq!(tech.rows[1], vec!["Jamie", "2", "1", "2.0", "1"]);
        assert_eq!(average_text(0, 0), "\u{2013}");
    }
}
