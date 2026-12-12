use alloc::string::String;
use alloc::vec::Vec;

use corpus::Category;

use crate::{Achievement, AchievementId, LocalizedText};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextCounts {
    pub completed: u32,
    pub completed_by_category: [u32; 4],
    pub best_wpm_non_marathon: f64,
    pub flawless: [bool; 3],
    pub completed_at_99: u32,
    pub chars_typed: u64,
    pub time_typed_ms: u64,
    pub topics: u32,
    pub articles: u32,
    pub domains: u32,
    pub languages: u32,
    pub improved: bool,
    pub challenge_met: bool,
}

#[must_use]
pub const fn category_slot(category: Category) -> usize {
    match category {
        Category::Short => 0,
        Category::Medium => 1,
        Category::Long => 2,
        Category::Marathon => 3,
    }
}

#[derive(Debug, Clone, Copy)]
enum Rule {
    Completed,
    CompletedIn(Category),
    Wpm(f64),
    Flawless(Category),
    Steady(u32),
    Chars(u64),
    TimeMs(u64),
    Topics(u32),
    Articles(u32),
    Domains(u32),
    Languages(u32),
    Improved,
    ChallengeMet,
}

impl Rule {
    fn holds(self, c: &TextCounts) -> bool {
        match self {
            Self::Completed => c.completed >= 1,
            Self::CompletedIn(category) => c
                .completed_by_category
                .get(category_slot(category))
                .is_some_and(|&n| n >= 1),
            Self::Wpm(wpm) => c.best_wpm_non_marathon >= wpm,
            Self::Flawless(category) => c
                .flawless
                .get(category_slot(category))
                .is_some_and(|&flawless| flawless),
            Self::Steady(n) => c.completed_at_99 >= n,
            Self::Chars(n) => c.chars_typed >= n,
            Self::TimeMs(ms) => c.time_typed_ms >= ms,
            Self::Topics(n) => c.topics >= n,
            Self::Articles(n) => c.articles >= n,
            Self::Domains(n) => c.domains >= n,
            Self::Languages(n) => c.languages >= n,
            Self::Improved => c.improved,
            Self::ChallengeMet => c.challenge_met,
        }
    }
}

#[derive(Debug)]
struct Def {
    id: &'static str,
    title: [&'static str; 2],
    condition: [&'static str; 2],
    rule: Rule,
}

const fn def(
    id: &'static str,
    title: [&'static str; 2],
    condition: [&'static str; 2],
    rule: Rule,
) -> Def {
    Def {
        id,
        title,
        condition,
        rule,
    }
}

const HOUR_MS: u64 = 60 * 60 * 1000;

static TEXT: [Def; 32] = [
    def(
        "first-passage",
        ["Erster Abschnitt", "First passage"],
        ["Schließe einen Abschnitt ab.", "Complete a passage."],
        Rule::Completed,
    ),
    def(
        "first-medium",
        ["Mittelstrecke", "Middle distance"],
        [
            "Schließe einen mittleren Abschnitt ab.",
            "Complete a medium passage.",
        ],
        Rule::CompletedIn(Category::Medium),
    ),
    def(
        "first-long",
        ["Langstrecke", "Long distance"],
        [
            "Schließe einen langen Abschnitt ab.",
            "Complete a long passage.",
        ],
        Rule::CompletedIn(Category::Long),
    ),
    def(
        "first-marathon",
        ["Marathon", "Marathon"],
        ["Schließe einen Marathon ab.", "Complete a marathon."],
        Rule::CompletedIn(Category::Marathon),
    ),
    def(
        "wpm-30",
        ["30 WPM", "30 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 30 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 30 words per minute.",
        ],
        Rule::Wpm(30.0),
    ),
    def(
        "wpm-40",
        ["40 WPM", "40 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 40 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 40 words per minute.",
        ],
        Rule::Wpm(40.0),
    ),
    def(
        "wpm-50",
        ["50 WPM", "50 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 50 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 50 words per minute.",
        ],
        Rule::Wpm(50.0),
    ),
    def(
        "wpm-60",
        ["60 WPM", "60 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 60 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 60 words per minute.",
        ],
        Rule::Wpm(60.0),
    ),
    def(
        "wpm-80",
        ["80 WPM", "80 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 80 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 80 words per minute.",
        ],
        Rule::Wpm(80.0),
    ),
    def(
        "wpm-100",
        ["100 WPM", "100 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 100 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 100 words per minute.",
        ],
        Rule::Wpm(100.0),
    ),
    def(
        "wpm-120",
        ["120 WPM", "120 WPM"],
        [
            "Schließe einen kurzen, mittleren oder langen Abschnitt mit 120 Wörtern pro Minute ab.",
            "Complete a short, medium, or long passage at 120 words per minute.",
        ],
        Rule::Wpm(120.0),
    ),
    def(
        "flawless-short",
        ["Fehlerfrei kurz", "Flawless short"],
        [
            "Schließe einen kurzen Abschnitt mit 100 % Genauigkeit ab.",
            "Complete a short passage at 100 % accuracy.",
        ],
        Rule::Flawless(Category::Short),
    ),
    def(
        "flawless-medium",
        ["Fehlerfrei mittel", "Flawless medium"],
        [
            "Schließe einen mittleren Abschnitt mit 100 % Genauigkeit ab.",
            "Complete a medium passage at 100 % accuracy.",
        ],
        Rule::Flawless(Category::Medium),
    ),
    def(
        "flawless-long",
        ["Fehlerfrei lang", "Flawless long"],
        [
            "Schließe einen langen Abschnitt mit 100 % Genauigkeit ab.",
            "Complete a long passage at 100 % accuracy.",
        ],
        Rule::Flawless(Category::Long),
    ),
    def(
        "steady",
        ["Beständig", "Steady"],
        [
            "Schließe zehn Abschnitte mit mindestens 99 % Genauigkeit ab.",
            "Complete ten passages at 99 % accuracy or more.",
        ],
        Rule::Steady(10),
    ),
    def(
        "chars-10k",
        ["10.000 Zeichen", "10,000 characters"],
        [
            "Tippe insgesamt 10.000 Zeichen, abgebrochene Marathons eingeschlossen.",
            "Type 10,000 characters in total, stopped marathons included.",
        ],
        Rule::Chars(10_000),
    ),
    def(
        "chars-50k",
        ["50.000 Zeichen", "50,000 characters"],
        [
            "Tippe insgesamt 50.000 Zeichen, abgebrochene Marathons eingeschlossen.",
            "Type 50,000 characters in total, stopped marathons included.",
        ],
        Rule::Chars(50_000),
    ),
    def(
        "chars-100k",
        ["100.000 Zeichen", "100,000 characters"],
        [
            "Tippe insgesamt 100.000 Zeichen, abgebrochene Marathons eingeschlossen.",
            "Type 100,000 characters in total, stopped marathons included.",
        ],
        Rule::Chars(100_000),
    ),
    def(
        "chars-500k",
        ["500.000 Zeichen", "500,000 characters"],
        [
            "Tippe insgesamt 500.000 Zeichen, abgebrochene Marathons eingeschlossen.",
            "Type 500,000 characters in total, stopped marathons included.",
        ],
        Rule::Chars(500_000),
    ),
    def(
        "chars-1m",
        ["Eine Million Zeichen", "One million characters"],
        [
            "Tippe insgesamt 1.000.000 Zeichen, abgebrochene Marathons eingeschlossen.",
            "Type 1,000,000 characters in total, stopped marathons included.",
        ],
        Rule::Chars(1_000_000),
    ),
    def(
        "time-1h",
        ["Eine Stunde", "One hour"],
        [
            "Tippe insgesamt eine Stunde lang.",
            "Type for one hour in total.",
        ],
        Rule::TimeMs(HOUR_MS),
    ),
    def(
        "time-10h",
        ["Zehn Stunden", "Ten hours"],
        [
            "Tippe insgesamt zehn Stunden lang.",
            "Type for ten hours in total.",
        ],
        Rule::TimeMs(10 * HOUR_MS),
    ),
    def(
        "topics-3",
        ["Drei Themen", "Three topics"],
        [
            "Schließe Abschnitte in 3 verschiedenen Themen ab, über alle Bereiche.",
            "Complete passages in 3 distinct topics, across domains.",
        ],
        Rule::Topics(3),
    ),
    def(
        "topics-5",
        ["Fünf Themen", "Five topics"],
        [
            "Schließe Abschnitte in 5 verschiedenen Themen ab, über alle Bereiche.",
            "Complete passages in 5 distinct topics, across domains.",
        ],
        Rule::Topics(5),
    ),
    def(
        "topics-10",
        ["Zehn Themen", "Ten topics"],
        [
            "Schließe Abschnitte in 10 verschiedenen Themen ab, über alle Bereiche.",
            "Complete passages in 10 distinct topics, across domains.",
        ],
        Rule::Topics(10),
    ),
    def(
        "articles-10",
        ["Zehn Artikel", "Ten articles"],
        [
            "Schließe Abschnitte aus 10 verschiedenen Artikeln ab.",
            "Complete passages of 10 distinct articles.",
        ],
        Rule::Articles(10),
    ),
    def(
        "articles-25",
        ["25 Artikel", "25 articles"],
        [
            "Schließe Abschnitte aus 25 verschiedenen Artikeln ab.",
            "Complete passages of 25 distinct articles.",
        ],
        Rule::Articles(25),
    ),
    def(
        "articles-50",
        ["50 Artikel", "50 articles"],
        [
            "Schließe Abschnitte aus 50 verschiedenen Artikeln ab.",
            "Complete passages of 50 distinct articles.",
        ],
        Rule::Articles(50),
    ),
    def(
        "domains-2",
        ["Zwei Bereiche", "Two domains"],
        [
            "Schließe Abschnitte in zwei Bereichen ab.",
            "Complete passages in two domains.",
        ],
        Rule::Domains(2),
    ),
    def(
        "languages-2",
        ["Zweisprachig", "Bilingual"],
        [
            "Schließe Abschnitte in beiden Sprachen ab.",
            "Complete passages in both languages.",
        ],
        Rule::Languages(2),
    ),
    def(
        "improved",
        ["Verbessert", "Improved"],
        [
            "Übertriff deine eigene Bestleistung bei einem Abschnitt.",
            "Beat your own best on a passage.",
        ],
        Rule::Improved,
    ),
    def(
        "challenge-met",
        ["Ziel erreicht", "Target met"],
        [
            "Erreiche die Bestleistung deiner Herausforderung bei einem Abschnitt.",
            "Meet your challenge's best on a passage.",
        ],
        Rule::ChallengeMet,
    ),
];

pub(crate) fn localized([de, en]: [&str; 2]) -> LocalizedText {
    LocalizedText {
        de: String::from(de),
        en: String::from(en),
    }
}

#[must_use]
pub fn text_achievements() -> Vec<Achievement> {
    TEXT.iter()
        .map(|def| Achievement {
            id: AchievementId::from(String::from(def.id)),
            title: localized(def.title),
            condition: localized(def.condition),
        })
        .collect()
}

#[must_use]
pub fn earned_text(counts: &TextCounts) -> Vec<AchievementId> {
    TEXT.iter()
        .filter(|def| def.rule.holds(counts))
        .map(|def| AchievementId::from(String::from(def.id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;

    use super::*;

    type Set = fn(&mut TextCounts);

    fn earned(set: Set) -> Vec<AchievementId> {
        let mut counts = TextCounts::default();
        set(&mut counts);
        earned_text(&counts)
    }

    #[test]
    fn text_table() {
        let rows: [(&str, Set, Set); 32] = [
            ("first-passage", |_| {}, |c| c.completed = 1),
            (
                "first-medium",
                |c| c.completed_by_category = [5, 0, 5, 5],
                |c| c.completed_by_category[1] = 1,
            ),
            (
                "first-long",
                |c| c.completed_by_category = [5, 5, 0, 5],
                |c| c.completed_by_category[2] = 1,
            ),
            (
                "first-marathon",
                |c| c.completed_by_category = [5, 5, 5, 0],
                |c| c.completed_by_category[3] = 1,
            ),
            (
                "wpm-30",
                |c| c.best_wpm_non_marathon = 29.99,
                |c| c.best_wpm_non_marathon = 30.0,
            ),
            (
                "wpm-40",
                |c| c.best_wpm_non_marathon = 39.99,
                |c| c.best_wpm_non_marathon = 40.0,
            ),
            (
                "wpm-50",
                |c| c.best_wpm_non_marathon = 49.99,
                |c| c.best_wpm_non_marathon = 50.0,
            ),
            (
                "wpm-60",
                |c| c.best_wpm_non_marathon = 59.99,
                |c| c.best_wpm_non_marathon = 60.0,
            ),
            (
                "wpm-80",
                |c| c.best_wpm_non_marathon = 79.99,
                |c| c.best_wpm_non_marathon = 80.0,
            ),
            (
                "wpm-100",
                |c| c.best_wpm_non_marathon = 99.99,
                |c| c.best_wpm_non_marathon = 100.0,
            ),
            (
                "wpm-120",
                |c| c.best_wpm_non_marathon = 119.99,
                |c| c.best_wpm_non_marathon = 120.0,
            ),
            (
                "flawless-short",
                |c| c.flawless = [false, true, true],
                |c| c.flawless[0] = true,
            ),
            (
                "flawless-medium",
                |c| c.flawless = [true, false, true],
                |c| c.flawless[1] = true,
            ),
            (
                "flawless-long",
                |c| c.flawless = [true, true, false],
                |c| c.flawless[2] = true,
            ),
            (
                "steady",
                |c| c.completed_at_99 = 9,
                |c| c.completed_at_99 = 10,
            ),
            (
                "chars-10k",
                |c| c.chars_typed = 9_999,
                |c| c.chars_typed = 10_000,
            ),
            (
                "chars-50k",
                |c| c.chars_typed = 49_999,
                |c| c.chars_typed = 50_000,
            ),
            (
                "chars-100k",
                |c| c.chars_typed = 99_999,
                |c| c.chars_typed = 100_000,
            ),
            (
                "chars-500k",
                |c| c.chars_typed = 499_999,
                |c| c.chars_typed = 500_000,
            ),
            (
                "chars-1m",
                |c| c.chars_typed = 999_999,
                |c| c.chars_typed = 1_000_000,
            ),
            (
                "time-1h",
                |c| c.time_typed_ms = 3_599_999,
                |c| c.time_typed_ms = 3_600_000,
            ),
            (
                "time-10h",
                |c| c.time_typed_ms = 35_999_999,
                |c| c.time_typed_ms = 36_000_000,
            ),
            ("topics-3", |c| c.topics = 2, |c| c.topics = 3),
            ("topics-5", |c| c.topics = 4, |c| c.topics = 5),
            ("topics-10", |c| c.topics = 9, |c| c.topics = 10),
            ("articles-10", |c| c.articles = 9, |c| c.articles = 10),
            ("articles-25", |c| c.articles = 24, |c| c.articles = 25),
            ("articles-50", |c| c.articles = 49, |c| c.articles = 50),
            ("domains-2", |c| c.domains = 1, |c| c.domains = 2),
            ("languages-2", |c| c.languages = 1, |c| c.languages = 2),
            ("improved", |c| c.improved = false, |c| c.improved = true),
            (
                "challenge-met",
                |c| c.challenge_met = false,
                |c| c.challenge_met = true,
            ),
        ];
        for (id, below, at) in rows {
            assert!(
                !earned(below).iter().any(|e| e.as_str() == id),
                "{id} below"
            );
            assert!(earned(at).iter().any(|e| e.as_str() == id), "{id} at");
        }
        let listed: BTreeSet<&str> = rows.iter().map(|row| row.0).collect();
        let defined: Vec<AchievementId> = text_achievements().into_iter().map(|a| a.id).collect();
        assert_eq!(defined.len(), 32);
        assert_eq!(
            defined
                .iter()
                .map(AchievementId::as_str)
                .collect::<BTreeSet<_>>(),
            listed
        );
    }

    #[test]
    fn only_the_conditions_met_are_earned() {
        let counts = TextCounts {
            completed: 1,
            completed_by_category: [0, 0, 0, 1],
            ..TextCounts::default()
        };
        assert_eq!(
            earned_text(&counts)
                .iter()
                .map(AchievementId::as_str)
                .collect::<Vec<_>>(),
            ["first-passage", "first-marathon"]
        );
    }
}
