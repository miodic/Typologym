//! Every interface string, in German and English.
//!
//! One `messages!` table defines `Msg`, `Msg::ALL`, `de`, and `en`, so a key without a text in both languages does not compile.

use api::ErrorCode;
use corpus::{Category, Lang, Topic};

macro_rules! messages {
    ($($name:ident => $de:literal, $en:literal;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Msg {
            $($name,)+
        }

        impl Msg {
            #[cfg(test)]
            pub(crate) const ALL: &[Self] = &[$(Self::$name,)+];
        }

        const fn de(msg: Msg) -> &'static str {
            match msg {
                $(Msg::$name => $de,)+
            }
        }

        const fn en(msg: Msg) -> &'static str {
            match msg {
                $(Msg::$name => $en,)+
            }
        }
    };
}

messages! {
    WhoIsTyping => "Wer tippt?", "Who's typing?";
    NewName => "Neuer Name", "New name";
    Add => "Hinzufügen", "Add";
    NobodyYet => "Noch niemand hier. Leg einen Namen an, um zu beginnen.", "Nobody here yet. Add a name to begin.";
    Library => "Bibliothek", "Library";
    Profile => "Profil", "Profile";
    SwitchPlayer => "Spieler wechseln", "Switch player";
    Loading => "Lädt …", "Loading …";
    Retry => "Erneut versuchen", "Try again";
    TopicBiology => "Biologie", "Biology";
    TopicPhysics => "Physik", "Physics";
    TopicChemistry => "Chemie", "Chemistry";
    TopicEarthScience => "Geowissenschaften", "Earth science";
    TopicMathematics => "Mathematik", "Mathematics";
    TopicComputerScience => "Informatik", "Computer science";
    Short => "Kurz", "Short";
    Medium => "Mittel", "Medium";
    Long => "Lang", "Long";
    Marathon => "Marathon", "Marathon";
    Characters => "Zeichen", "characters";
    Wpm => "WPM", "WPM";
    Accuracy => "Genauigkeit", "accuracy";
    Time => "Zeit", "time";
    Best => "Bestwert", "Best";
    StartHint => "Tippe einfach los. Absätze enden mit Enter.", "Just start typing. Paragraphs end with Enter.";
    EscLeaves => "Esc beendet ohne Wertung", "Esc leaves without a record";
    EscStops => "Esc stoppt und speichert", "Esc stops and saves";
    Saving => "Wird gespeichert …", "Saving …";
    AdaptedFrom => "Bearbeitet nach dem Wikipedia-Artikel ", "Adapted from the Wikipedia article ";
    PersonalBest => "Persönliche Bestleistung", "Personal best";
    PreviousBest => "Bisherige Bestleistung", "Previous best";
    FirstTry => "Dein erster Durchgang mit diesem Text", "Your first run of this passage";
    Leaderboard => "Bestenliste", "Leaderboard";
    NoEntries => "Noch keine Einträge.", "No entries yet.";
    Again => "Nochmal", "Again";
    Stopped => "Gestoppt", "Stopped";
    Completed => "Abgeschlossen", "Completed";
    Paragraphs => "Absätze", "Paragraphs";
    ParagraphOf => "von", "of";
    FromStart => "Von vorn", "From the start";
    ContinueFrom => "Weiter ab Absatz", "Continue from paragraph";
    WpmOverTime => "WPM im Verlauf", "WPM over time";
    BestsByLength => "Bestwerte nach Länge", "Bests by length";
    BestsByPassage => "Bestwerte nach Text", "Bests by passage";
    Recent => "Letzte Durchgänge", "Recent runs";
    NoHistory => "Noch keine Durchgänge. Wähle einen Text in der Bibliothek.", "No runs yet. Pick a passage in the library.";
    Collection => "Sammlung", "Collection";
    CollectionEmpty => "Schließe einen Text ab, und sein Artikel kommt in deine Sammlung.", "Finish a passage, and its article joins your collection.";
    Language => "Sprache", "Language";
    ErrInvalidName => "Ein Name hat 1 bis 32 Zeichen und keine Steuerzeichen.", "A name has 1 to 32 characters and no control characters.";
    ErrNameTaken => "Diesen Namen gibt es hier schon.", "That name already exists here.";
    ErrNotFound => "Das gibt es nicht mehr.", "That no longer exists.";
    ErrInvalidAttempt => "Der Server hat diesen Durchgang nicht angenommen.", "The server did not accept this run.";
    ErrInternal => "Auf dem Server ist ein Fehler aufgetreten.", "The server ran into an error.";
    ErrNetwork => "Der Server ist nicht erreichbar.", "The server cannot be reached.";
    ErrUnexpected => "Unerwartete Antwort vom Server.", "Unexpected answer from the server.";
    LangNotSaved => "Die Sprache wurde nicht gespeichert. Versuche es noch einmal.", "The language was not saved. Try again.";
    StatsUnavailable => "Bestwerte und Fortsetzungen konnten nicht geladen werden.", "Bests and continue offers could not be loaded.";
}

pub(crate) const fn text(lang: Lang, msg: Msg) -> &'static str {
    match lang {
        Lang::De => de(msg),
        Lang::En => en(msg),
    }
}

pub(crate) const fn error_text(lang: Lang, code: ErrorCode) -> &'static str {
    text(
        lang,
        match code {
            ErrorCode::InvalidName => Msg::ErrInvalidName,
            ErrorCode::NameTaken => Msg::ErrNameTaken,
            ErrorCode::NotFound => Msg::ErrNotFound,
            ErrorCode::InvalidAttempt => Msg::ErrInvalidAttempt,
            ErrorCode::Internal => Msg::ErrInternal,
        },
    )
}

pub(crate) const fn topic(topic: Topic) -> Msg {
    match topic {
        Topic::Biology => Msg::TopicBiology,
        Topic::Physics => Msg::TopicPhysics,
        Topic::Chemistry => Msg::TopicChemistry,
        Topic::EarthScience => Msg::TopicEarthScience,
        Topic::Mathematics => Msg::TopicMathematics,
        Topic::ComputerScience => Msg::TopicComputerScience,
    }
}

pub(crate) const fn category(category: Category) -> Msg {
    match category {
        Category::Short => Msg::Short,
        Category::Medium => Msg::Medium,
        Category::Long => Msg::Long,
        Category::Marathon => Msg::Marathon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_text() {
        for &msg in Msg::ALL {
            for lang in Lang::ALL {
                assert!(!text(lang, msg).trim().is_empty(), "{msg:?} in {lang}");
            }
        }
    }
}
