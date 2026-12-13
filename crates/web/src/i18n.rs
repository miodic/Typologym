//! Every interface string, in German and English.
//!
//! One `messages!` table defines `Msg`, `Msg::ALL`, `de`, and `en`, so a key without a text in both languages does not compile.

use api::ErrorCode;
use corpus::{Category, Lang, LocalizedText};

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
    Typing => "Tippen", "Typing";
    Code => "Code", "Code";
    CodeJudgeUnavailable => "Der Prüfer ist gerade nicht erreichbar. Du kannst die Aufgaben lesen, aber nicht einreichen.", "The judge is unavailable right now. You can read the problems, but not submit.";
    CodeSolved => "gelöst", "solved";
    CodeDifficulty => "Schwierigkeit", "Difficulty";
    CodeBestTime => "Bestzeit", "Best time";
    CodeFewestInstructions => "Wenigste Instruktionen", "Fewest instructions";
    CodeInstructions => "Instruktionen", "instructions";
    CodeTarget => "Ziel", "target";
    CodeSignature => "Signatur", "Signature";
    CodeAllProblems => "Alle Aufgaben", "All problems";
    CodeSubmit => "Einreichen", "Submit";
    CodeSubmitKey => "Strg+Enter reicht ein", "Ctrl+Enter submits";
    CodeClockStarts => "Die Uhr startet beim ersten Tastendruck.", "The clock starts at the first keystroke.";
    CodeChecking => "Wird geprüft …", "Checking …";
    CodeAccepted => "Gelöst", "Solved";
    CodeWithinTarget => "im Ziel", "within the target";
    CodeAboveTarget => "über dem Ziel", "above the target";
    CodeAgain => "Neuer Durchgang", "New run";
    CodeTestFailed => "Falsches Ergebnis in Test", "Wrong answer in test";
    CodeCall => "Aufruf", "Call";
    CodeExpected => "Erwartet", "Expected";
    CodeGot => "Erhalten", "Got";
    CodeCompileError => "Der Code lässt sich nicht übersetzen", "The code does not compile";
    CodeLine => "Zeile", "line";
    CodeRuntimeError => "Fehler beim Ausführen", "Error while running";
    CodeInTest => "in Test", "in test";
    CodeCrash => "Das Programm ist abgestürzt, zum Beispiel durch zu tiefe Rekursion.", "The program crashed, for example from too deep a recursion.";
    CodeTimeLimit => "Zeitlimit überschritten: Die Lösung rechnete länger als 2 Sekunden.", "Time limit exceeded: the solution computed for longer than 2 seconds.";
    CodeMemoryLimit => "Speicherlimit überschritten: Die Lösung brauchte mehr als 256 MB.", "Memory limit exceeded: the solution needed more than 256 MB.";
    CodeJudgeError => "Der Prüfer konnte die Lösung nicht prüfen.", "The judge could not check the solution.";
    CodeClockRuns => "Die Uhr läuft weiter.", "The clock keeps running.";
    CodeExpired => "Dieser Durchgang ist abgelaufen", "This run has expired";
    CodeExpiredHint => "Ein Durchgang dauert höchstens 24 Stunden. Starte einen neuen Durchgang.", "A run lasts at most 24 hours. Start a new run.";
    CodeNewAchievements => "Neue Erfolge", "New achievements";
    CodeProgress => "Fortschritt", "Progress";
    CodeEfficient => "effizient", "efficient";
    CodeAchievements => "Code-Erfolge", "Code achievements";
    CodeNotSolved => "noch nicht gelöst", "not solved yet";
    CodePreviousBest => "Bisherige Bestleistung", "Previous best";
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
    Domain => "Bereich", "Domain";
    Topics => "Themen", "Topics";
    SearchTitles => "Titel suchen", "Search titles";
    SortBy => "Sortierung", "Sort";
    SortAlpha => "A–Z", "A–Z";
    SortRecent => "Zuletzt gespielt", "Recently played";
    SortUntried => "Ungespielte zuerst", "Untried first";
    AllTopicsMatches => "Treffer in allen Themen", "Matches in all topics";
    NoMatches => "Kein Titel passt zu dieser Suche.", "No title matches this search.";
    NoTextsInLang => "Dieser Bereich hat keine Texte in dieser Sprache.", "This domain has no texts in this language.";
    YourBest => "Dein Bestwert", "Your best";
    Met => "erreicht", "met";
    NotYetMet => "noch offen", "not yet met";
    Challenge => "Herausforderung", "Challenge";
    ChallengeHint => "Die Bestwerte der gewählten Person erscheinen in der Bibliothek als Ziele neben deinen.", "The chosen player's bests appear in the library as targets beside yours.";
    NoChallenge => "Keine", "None";
    NobodyElse => "Lege eine zweite Person an, um sie als Herausforderung zu wählen.", "Add a second player to choose them as a challenge.";
    Achievements => "Erfolge", "Achievements";
    NewAchievements => "Neu erreicht", "Newly earned";
    Earned => "erreicht am", "earned";
    Overall => "Insgesamt", "Overall";
    CharsTyped => "Zeichen getippt", "characters typed";
    TimeTyped => "Zeit getippt", "time typed";
    Language => "Sprache", "Language";
    ErrInvalidName => "Ein Name hat 1 bis 32 Zeichen und keine Steuerzeichen.", "A name has 1 to 32 characters and no control characters.";
    ErrNameTaken => "Diesen Namen gibt es hier schon.", "That name already exists here.";
    ErrNotFound => "Das gibt es nicht mehr.", "That no longer exists.";
    ErrInvalidAttempt => "Der Server hat diesen Durchgang nicht angenommen.", "The server did not accept this run.";
    ErrInvalidSubmission => "Der Server hat diese Lösung nicht angenommen.", "The server did not accept this submission.";
    ErrInvalidChallenge => "Diese Herausforderung geht nicht. Wähle eine andere Person.", "That challenge is not possible. Choose another player.";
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
            ErrorCode::InvalidChallenge => Msg::ErrInvalidChallenge,
            ErrorCode::InvalidSubmission => Msg::ErrInvalidSubmission,
            ErrorCode::Internal => Msg::ErrInternal,
        },
    )
}

/// `Ziel von Ada` or `Ada's target`.
pub(crate) fn target_of(lang: Lang, name: &str) -> alloc::string::String {
    match lang {
        Lang::De => alloc::format!("Ziel von {name}"),
        Lang::En => alloc::format!("{name}'s target"),
    }
}

pub(crate) fn show_all(lang: Lang, n: usize) -> alloc::string::String {
    let n = crate::figures::thousands(u64::try_from(n).unwrap_or(u64::MAX), lang);
    match lang {
        Lang::De => alloc::format!("Alle {n} anzeigen"),
        Lang::En => alloc::format!("Show all {n}"),
    }
}

pub(crate) fn localized(lang: Lang, text: &LocalizedText) -> &str {
    match lang {
        Lang::De => &text.de,
        Lang::En => &text.en,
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
