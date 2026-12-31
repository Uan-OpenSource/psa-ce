//! A person's own settings that follow them (#128), the server's commands: the theme and the
//! favourite reports (#106). Every signed-in person has their own.

use super::*;

/// The person's theme choice ("system", or a theme's id), or None until they choose.
pub(crate) fn my_theme(s: &Ctx) -> R<Option<String>> {
    let me = s.user_id()?;
    s.desk()?.my_theme(me)
}

pub(crate) fn set_my_theme(s: &Ctx, theme: String) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.set_my_theme(me, &theme, now())
}

pub(crate) fn report_favourites(s: &Ctx) -> R<Vec<ReportKind>> {
    let me = s.user_id()?;
    s.desk()?.report_favourites(me)
}

pub(crate) fn set_report_favourite(s: &Ctx, kind: ReportKind, on: bool) -> R<Vec<ReportKind>> {
    let me = s.user_id()?;
    s.desk()?.set_report_favourite(me, kind, on, now())
}
