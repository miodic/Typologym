//! The interface strings of the code section, in German and English, until they join the table in `i18n`.

use corpus::Lang;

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
    Code => "Code", "Code";
    JudgeUnavailable => "Der Prüfer ist gerade nicht erreichbar. Du kannst die Aufgaben lesen, aber nicht einreichen.", "The judge is unavailable right now. You can read the problems, but not submit.";
    Solved => "gelöst", "solved";
    Difficulty => "Schwierigkeit", "Difficulty";
    BestTime => "Bestzeit", "Best time";
    FewestInstructions => "Wenigste Instruktionen", "Fewest instructions";
    Instructions => "Instruktionen", "instructions";
    Target => "Ziel", "target";
    Signature => "Signatur", "Signature";
    AllProblems => "Alle Aufgaben", "All problems";
    Submit => "Einreichen", "Submit";
    SubmitKey => "Strg+Enter reicht ein", "Ctrl+Enter submits";
    ClockStarts => "Die Uhr startet beim ersten Tastendruck.", "The clock starts at the first keystroke.";
    Checking => "Wird geprüft …", "Checking …";
    Accepted => "Gelöst", "Solved";
    WithinTarget => "im Ziel", "within the target";
    AboveTarget => "über dem Ziel", "above the target";
    Again => "Neuer Durchgang", "New run";
    TestFailed => "Falsches Ergebnis in Test", "Wrong answer in test";
    Call => "Aufruf", "Call";
    Expected => "Erwartet", "Expected";
    Got => "Erhalten", "Got";
    CompileError => "Der Code lässt sich nicht übersetzen", "The code does not compile";
    Line => "Zeile", "line";
    RuntimeError => "Fehler beim Ausführen", "Error while running";
    InTest => "in Test", "in test";
    Crash => "Das Programm ist abgestürzt, zum Beispiel durch zu tiefe Rekursion.", "The program crashed, for example from too deep a recursion.";
    TimeLimit => "Zeitlimit überschritten: Die Lösung rechnete länger als 2 Sekunden.", "Time limit exceeded: the solution computed for longer than 2 seconds.";
    MemoryLimit => "Speicherlimit überschritten: Die Lösung brauchte mehr als 256 MB.", "Memory limit exceeded: the solution needed more than 256 MB.";
    JudgeError => "Der Prüfer konnte die Lösung nicht prüfen.", "The judge could not check the solution.";
    ClockRuns => "Die Uhr läuft weiter.", "The clock keeps running.";
    NewAchievements => "Neue Erfolge", "New achievements";
    Progress => "Fortschritt", "Progress";
    Efficient => "effizient", "efficient";
    Achievements => "Code-Erfolge", "Code achievements";
    EarnedOn => "erreicht am", "earned";
    NotSolved => "noch nicht gelöst", "not solved yet";
}

pub(crate) const fn text(lang: Lang, msg: Msg) -> &'static str {
    match lang {
        Lang::De => de(msg),
        Lang::En => en(msg),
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
