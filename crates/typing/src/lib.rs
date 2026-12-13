//! The typing session state machine and its statistics.
//!
//! A wrong key never advances the cursor, so every completed session typed its passage correctly, and accuracy is `typed / (typed + errors)`.
//! Time enters only as `Millis` the caller passes in, and the clock starts at the first keystroke and freezes at the completing one.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec;
use core::cmp::Ordering;
use core::time::Duration;

use corpus::{ParagraphIdx, Passage, Token};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Millis(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    Correct,
    Wrong,
    Completed,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Counts {
    pub typed: u32,
    pub errors: u32,
    pub elapsed: Duration,
}

impl Counts {
    #[must_use]
    pub const fn keystrokes(&self) -> u32 {
        self.typed.saturating_add(self.errors)
    }

    #[must_use]
    pub fn wpm(&self) -> f64 {
        if self.typed == 0 || self.elapsed.is_zero() {
            return 0.0;
        }
        f64::from(self.typed) / 5.0 / (self.elapsed.as_secs_f64() / 60.0)
    }

    #[must_use]
    pub fn accuracy(&self) -> f64 {
        match self.keystrokes() {
            0 => 0.0,
            keystrokes => f64::from(self.typed) / f64::from(keystrokes),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Score {
    typed: u32,
    errors: u32,
    wpm: f64,
}

impl Score {
    #[must_use]
    pub fn of(counts: &Counts) -> Self {
        Self {
            typed: counts.typed,
            errors: counts.errors,
            wpm: counts.wpm(),
        }
    }

    #[must_use]
    pub const fn wpm(&self) -> f64 {
        self.wpm
    }

    #[must_use]
    pub fn accuracy(&self) -> f64 {
        Counts {
            typed: self.typed,
            errors: self.errors,
            elapsed: Duration::ZERO,
        }
        .accuracy()
    }

    const fn keystrokes_or_one(&self) -> u64 {
        let keystrokes = self.typed as u64 + self.errors as u64;
        if keystrokes == 0 { 1 } else { keystrokes }
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = u128::from(self.typed) * u128::from(other.keystrokes_or_one());
        let rhs = u128::from(other.typed) * u128::from(self.keystrokes_or_one());
        lhs.cmp(&rhs).then_with(|| self.wpm.total_cmp(&other.wpm))
    }
}

impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Score {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Score {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Summary {
    pub counts: Counts,
    pub completed: bool,
    pub paragraph_reached: ParagraphIdx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    token: usize,
    ch: char,
}

#[derive(Debug, Clone)]
pub struct Session {
    targets: Box<[Target]>,
    pos: usize,
    errors: u32,
    error_tokens: Box<[u64]>,
    paragraph_starts: Box<[usize]>,
    first_paragraph: ParagraphIdx,
    started: Option<Millis>,
    ended: Option<Millis>,
}

impl Session {
    #[must_use]
    pub fn new(passage: &Passage) -> Self {
        let tokens = passage.tokens();
        let targets = tokens
            .iter()
            .enumerate()
            .filter_map(|(token, kind)| match kind {
                Token::Type { ch, .. } => Some(Target { token, ch: *ch }),
                Token::Show { .. } => None,
            })
            .collect();
        Self {
            targets,
            pos: 0,
            errors: 0,
            error_tokens: vec![0; tokens.len().div_ceil(64)].into_boxed_slice(),
            paragraph_starts: passage.paragraph_starts().into(),
            first_paragraph: passage.first_paragraph(),
            started: None,
            ended: None,
        }
    }

    pub fn input(&mut self, ch: char, now: Millis) -> Outcome {
        let Some(target) = self.targets.get(self.pos).copied() else {
            return Outcome::Ignored;
        };
        self.started.get_or_insert(now);
        if ch != target.ch {
            self.errors = self.errors.saturating_add(1);
            if let Some(word) = self.error_tokens.get_mut(target.token / 64) {
                *word |= 1 << (target.token % 64);
            }
            return Outcome::Wrong;
        }
        self.pos += 1;
        if self.is_completed() {
            self.ended = Some(now);
            Outcome::Completed
        } else {
            Outcome::Correct
        }
    }

    #[must_use]
    pub fn cursor(&self) -> Option<usize> {
        self.targets.get(self.pos).map(|target| target.token)
    }

    #[must_use]
    pub fn had_error(&self, token: usize) -> bool {
        self.error_tokens
            .get(token / 64)
            .is_some_and(|word| word & (1 << (token % 64)) != 0)
    }

    #[must_use]
    pub fn counts(&self, now: Millis) -> Counts {
        let elapsed = self.started.map_or(Duration::ZERO, |started| {
            let end = self.ended.unwrap_or(now);
            Duration::from_millis(end.0.saturating_sub(started.0))
        });
        Counts {
            typed: u32::try_from(self.pos).unwrap_or(u32::MAX),
            errors: self.errors,
            elapsed,
        }
    }

    #[must_use]
    pub fn paragraph_reached(&self) -> ParagraphIdx {
        let reached = match self.cursor() {
            Some(cursor) => self
                .paragraph_starts
                .partition_point(|&start| start <= cursor),
            None => self.paragraph_starts.len(),
        };
        let offset = u32::try_from(reached.saturating_sub(1)).unwrap_or(u32::MAX);
        ParagraphIdx::from(self.first_paragraph.get().saturating_add(offset))
    }

    #[must_use]
    pub fn is_completed(&self) -> bool {
        self.pos == self.targets.len()
    }

    #[must_use]
    pub fn stop(self, now: Millis) -> Summary {
        Summary {
            counts: self.counts(now),
            completed: self.is_completed(),
            paragraph_reached: self.paragraph_reached(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec::Vec;
    use corpus::{Article, Block, Category, Header, HeadingLevel, Lang, Revision, Span};

    fn article(blocks: Vec<Block>) -> Article {
        Article {
            header: Header {
                title: "Test".to_string(),
                qid: "Q1".parse().unwrap(),
                lang: Lang::En,
                topic: "physics".parse().unwrap(),
                revision: Revision::from(1),
                url: "https://example.org".to_string(),
                license: "CC BY-SA 4.0".to_string(),
            },
            blocks,
        }
    }

    fn para(text: &str) -> Block {
        Block::Paragraph(vec![Span::Text(text.to_string())])
    }

    fn shown(text: &str) -> Span {
        Span::Shown(text.to_string())
    }

    fn section(text: &str) -> Block {
        Block::Heading {
            level: HeadingLevel::Section,
            text: text.to_string(),
        }
    }

    fn marathon(blocks: Vec<Block>) -> Passage {
        article(blocks).passage(Category::Marathon).unwrap()
    }

    fn type_all(session: &mut Session, text: &str, now: Millis) -> Vec<Outcome> {
        text.chars().map(|ch| session.input(ch, now)).collect()
    }

    #[test]
    fn wrong_key_does_not_advance() {
        let mut session = Session::new(&marathon(vec![para("ab")]));
        assert_eq!(session.cursor(), Some(0));
        assert_eq!(session.input('x', Millis(0)), Outcome::Wrong);
        assert_eq!(session.cursor(), Some(0));
        assert_eq!(session.counts(Millis(0)).errors, 1);
        assert_eq!(session.counts(Millis(0)).typed, 0);
        assert_eq!(session.input('a', Millis(1)), Outcome::Correct);
        assert_eq!(session.cursor(), Some(1));
    }

    #[test]
    fn shown_tokens_are_skipped() {
        let passage = marathon(vec![
            section("Title"),
            Block::Paragraph(vec![
                shown("ω"),
                Span::Text("a".to_string()),
                shown("π"),
                Span::Text("b".to_string()),
            ]),
        ]);
        let mut session = Session::new(&passage);
        assert_eq!(session.cursor(), Some(2));
        assert_eq!(session.input('a', Millis(0)), Outcome::Correct);
        assert_eq!(session.cursor(), Some(4));
        assert_eq!(session.counts(Millis(0)).typed, 1);
    }

    #[test]
    fn enter_types_a_break() {
        let mut session = Session::new(&marathon(vec![para("a"), para("b")]));
        assert_eq!(session.input('a', Millis(0)), Outcome::Correct);
        assert_eq!(session.input('b', Millis(0)), Outcome::Wrong);
        assert_eq!(session.input('\n', Millis(0)), Outcome::Correct);
        assert_eq!(session.input('b', Millis(0)), Outcome::Completed);
    }

    #[test]
    fn complete() {
        let mut session = Session::new(&marathon(vec![para("ab"), section("Trailing")]));
        assert!(!session.is_completed());
        assert_eq!(
            type_all(&mut session, "abab", Millis(0)),
            [
                Outcome::Correct,
                Outcome::Completed,
                Outcome::Ignored,
                Outcome::Ignored
            ]
        );
        assert!(session.is_completed());
        assert_eq!(session.cursor(), None);
        assert_eq!(session.counts(Millis(0)).keystrokes(), 2);

        let mut empty = Session::new(&marathon(vec![section("Only a heading")]));
        assert!(empty.is_completed());
        assert_eq!(empty.input('a', Millis(0)), Outcome::Ignored);
    }

    #[test]
    fn clock_starts_at_first_key() {
        let mut session = Session::new(&marathon(vec![para("abc")]));
        assert_eq!(session.counts(Millis(5_000)).elapsed, Duration::ZERO);
        let _ = session.input('x', Millis(10_000));
        let _ = session.input('a', Millis(11_000));
        assert_eq!(
            session.counts(Millis(13_000)).elapsed,
            Duration::from_secs(3)
        );
        let _ = type_all(&mut session, "bc", Millis(16_000));
        assert_eq!(
            session.counts(Millis(99_000)).elapsed,
            Duration::from_secs(6)
        );
        assert_eq!(session.counts(Millis(0)).elapsed, Duration::from_secs(6));
    }

    #[test]
    fn wpm_and_accuracy_table() {
        let cases = [
            (0, 0, Duration::ZERO, 0.0, 0.0),
            (0, 3, Duration::from_secs(10), 0.0, 0.0),
            (5, 0, Duration::ZERO, 0.0, 1.0),
            (50, 0, Duration::from_secs(60), 10.0, 1.0),
            (300, 100, Duration::from_secs(60), 60.0, 0.75),
            (250, 0, Duration::from_secs(30), 100.0, 1.0),
            (1, 1, Duration::from_millis(1_500), 8.0, 0.5),
        ];
        for (typed, errors, elapsed, wpm, accuracy) in cases {
            let counts = Counts {
                typed,
                errors,
                elapsed,
            };
            assert!(
                (counts.wpm() - wpm).abs() < 1e-9,
                "{counts:?} wpm {}",
                counts.wpm()
            );
            assert!(
                (counts.accuracy() - accuracy).abs() < 1e-9,
                "{counts:?} accuracy {}",
                counts.accuracy()
            );
        }
    }

    fn score(typed: u32, errors: u32, wpm: f64) -> Score {
        Score::of(&Counts {
            typed,
            errors,
            elapsed: Duration::from_secs_f64(f64::from(typed) / 5.0 / wpm * 60.0),
        })
    }

    #[test]
    fn score_order() {
        let ranked = [
            score(1_000, 0, 2.0),
            score(999, 1, 90.0),
            score(992, 8, 60.0),
            score(992, 8, 59.0),
        ];
        for pair in ranked.windows(2) {
            assert!(pair[0] > pair[1], "{:?} > {:?}", pair[0], pair[1]);
        }
        let half = Score::of(&Counts {
            typed: 1,
            errors: 1,
            elapsed: Duration::from_secs(2),
        });
        let also_half = Score::of(&Counts {
            typed: 2,
            errors: 2,
            elapsed: Duration::from_secs(4),
        });
        assert_eq!(half.wpm(), also_half.wpm());
        assert_eq!(half, also_half);
        assert_eq!(half.cmp(&also_half), core::cmp::Ordering::Equal);
        let nothing = Score::of(&Counts {
            typed: 0,
            errors: 0,
            elapsed: Duration::ZERO,
        });
        assert!(nothing < half);
        assert!(score(1, 3, 10.0) > nothing);
        assert!(score(1, 1, 7.0) > half);
        let huge = Score::of(&Counts {
            typed: u32::MAX,
            errors: u32::MAX - 1,
            elapsed: Duration::from_secs(1),
        });
        assert!(huge > half);
        assert!(score(u32::MAX, 0, 1.0) > huge);
    }

    #[test]
    fn marks_errors() {
        let passage = marathon(vec![Block::Paragraph(vec![
            Span::Text("ab".to_string()),
            shown("ω"),
            Span::Text("c".to_string()),
        ])]);
        let mut session = Session::new(&passage);
        let _ = type_all(&mut session, "xxa", Millis(0));
        let _ = type_all(&mut session, "bzc", Millis(0));
        let marked: Vec<usize> = (0..passage.tokens().len() + 2)
            .filter(|&token| session.had_error(token))
            .collect();
        assert_eq!(marked, [0, 3]);
        assert_eq!(session.counts(Millis(0)).errors, 3);
    }

    #[test]
    fn paragraph_reached() {
        let full = article(vec![
            para("a"),
            section("S"),
            para("b"),
            Block::Paragraph(vec![shown("ω"), Span::Text("c".to_string())]),
            para("d"),
        ]);
        let passage = full.marathon_from(ParagraphIdx::from(1)).unwrap();
        let mut session = Session::new(&passage);
        let reached = |session: &Session| session.paragraph_reached().get();
        assert_eq!(reached(&session), 1);
        let _ = session.input('b', Millis(0));
        assert_eq!(
            reached(&session),
            1,
            "the cursor on the break stays in its paragraph"
        );
        let _ = session.input('\n', Millis(0));
        assert_eq!(reached(&session), 2);
        let _ = type_all(&mut session, "c\n", Millis(0));
        assert_eq!(reached(&session), 3);
        let _ = session.input('d', Millis(0));
        assert!(session.is_completed());
        assert_eq!(reached(&session), 3);
    }

    #[test]
    fn summary_of_a_stopped_session() {
        let full = article(vec![para("ab"), para("cd"), para("ef")]);
        let mut session = Session::new(&full.marathon_from(ParagraphIdx::from(1)).unwrap());
        let _ = type_all(&mut session, "cxd\ne", Millis(1_000));
        let summary = session.stop(Millis(4_000));
        assert_eq!(
            summary,
            Summary {
                counts: Counts {
                    typed: 4,
                    errors: 1,
                    elapsed: Duration::from_secs(3),
                },
                completed: false,
                paragraph_reached: ParagraphIdx::from(2),
            }
        );
    }
}
