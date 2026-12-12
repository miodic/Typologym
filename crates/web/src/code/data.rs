//! A localized text in the interface language, and one submission of a run as the problem screen hands it on.

use alloc::string::String;

use corpus::Lang;

pub(crate) fn localized(text: &api::LocalizedText, lang: Lang) -> &str {
    match lang {
        Lang::De => &text.de,
        Lang::En => &text.en,
    }
}

/// One submission of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub(crate) code: String,
    pub(crate) elapsed_ms: u64,
    pub(crate) first_submission: bool,
}
