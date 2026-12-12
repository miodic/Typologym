//! The static rendering of a paragraph: its tokens grouped into runs by style and error mark.

use alloc::string::String;
use alloc::vec::Vec;

use corpus::{Style, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) style: Style,
    pub(crate) error: bool,
    pub(crate) text: String,
}

impl Run {
    /// A plain run renders as a bare text node, every other run as one `<span>`.
    pub(crate) fn is_plain(&self) -> bool {
        self.style == Style::Text && !self.error
    }

    pub(crate) const fn class(&self) -> &'static str {
        match (self.style, self.error) {
            (Style::Text, false) => "",
            (Style::Text, true) => "err",
            (Style::Math, false) => "math",
            (Style::Math, true) => "math err",
            (Style::Section | Style::Subsection | Style::Shown | Style::Skipped, _) => "skip",
            (Style::Break, _) => "brk",
        }
    }
}

/// The paragraph's break token, which CSS draws as `::after` on the paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tail {
    None,
    Break,
    BreakError,
}

/// Groups `tokens` into runs, where `error(i)` says whether a wrong key was pressed on token `i`.
/// A trailing break leaves the runs and becomes the `Tail`.
pub(crate) fn paragraph_runs(tokens: &[Token], error: impl Fn(usize) -> bool) -> (Vec<Run>, Tail) {
    let mut runs: Vec<Run> = Vec::new();
    let mut tail = Tail::None;
    for (i, token) in tokens.iter().enumerate() {
        let (style, error, text) = match token {
            Token::Type {
                style: Style::Break,
                ..
            } => {
                tail = if error(i) {
                    Tail::BreakError
                } else {
                    Tail::Break
                };
                continue;
            }
            Token::Type { ch, style } => (*style, error(i), Piece::Char(*ch)),
            Token::Show { text, style } => (*style, false, Piece::Str(text)),
        };
        let extend = runs
            .last()
            .is_some_and(|run| run.style == style && run.error == error);
        if !extend {
            runs.push(Run {
                style,
                error,
                text: String::new(),
            });
        }
        if let Some(run) = runs.last_mut() {
            text.push_to(&mut run.text);
        }
    }
    (runs, tail)
}

enum Piece<'a> {
    Char(char),
    Str(&'a str),
}

impl Piece<'_> {
    fn push_to(self, out: &mut String) {
        match self {
            Self::Char(ch) => out.push(ch),
            Self::Str(s) => out.push_str(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    fn typed(s: &str, style: Style) -> impl Iterator<Item = Token> + '_ {
        s.chars().map(move |ch| Token::Type { ch, style })
    }

    fn show(s: &str) -> Token {
        Token::Show {
            text: s.to_string(),
            style: Style::Shown,
        }
    }

    #[test]
    fn paragraph_runs() {
        let mut tokens: Vec<Token> = typed("ab", Style::Text).collect();
        tokens.extend(typed("x^2", Style::Math));
        tokens.push(show("ʃ"));
        tokens.push(show("ω"));
        tokens.extend(typed("cde", Style::Text));
        tokens.push(Token::Type {
            ch: '\n',
            style: Style::Break,
        });
        let errors = [3, 6, 8, 9, 10];
        let (runs, tail) = super::paragraph_runs(&tokens, |i| errors.contains(&i));
        let got: Vec<(&str, &str)> = runs.iter().map(|r| (r.class(), r.text.as_str())).collect();
        assert_eq!(
            got,
            [
                ("", "ab"),
                ("math", "x"),
                ("math err", "^"),
                ("math", "2"),
                ("skip", "ʃω"),
                ("", "c"),
                ("err", "de"),
            ],
            "a shown token never carries an error mark"
        );
        assert_eq!(tail, Tail::BreakError);

        let (runs, tail) = super::paragraph_runs(&tokens, |_| false);
        assert_eq!(runs.len(), 4);
        assert_eq!(tail, Tail::Break);
        let (runs, tail) = super::paragraph_runs(&tokens[..2], |_| false);
        assert_eq!(runs.len(), 1);
        assert_eq!(tail, Tail::None);
        assert_eq!(
            super::paragraph_runs(&[], |_| true),
            (Vec::new(), Tail::None)
        );
    }

    #[test]
    fn run_count_is_bounded_by_changes() {
        let mut tokens: Vec<Token> = Vec::new();
        for i in 0..200 {
            match i % 7 {
                0 => tokens.extend(typed("a+b", Style::Math)),
                3 => tokens.push(show("ω")),
                _ => tokens.extend(typed("word ", Style::Text)),
            }
        }
        tokens.push(Token::Type {
            ch: '\n',
            style: Style::Break,
        });
        for stride in [0, 1, 2, 5, 13] {
            let error = |i: usize| stride != 0 && i.is_multiple_of(stride);
            let (runs, _) = super::paragraph_runs(&tokens, error);
            let key = |i: usize, t: &Token| match t {
                Token::Type { style, .. } => (*style, error(i)),
                Token::Show { style, .. } => (*style, false),
            };
            let changes = tokens
                .windows(2)
                .enumerate()
                .filter(|&(i, w)| {
                    !matches!(
                        w[1],
                        Token::Type {
                            style: Style::Break,
                            ..
                        }
                    ) && key(i, &w[0]) != key(i + 1, &w[1])
                })
                .count();
            assert!(
                runs.len() <= changes + 1,
                "{} runs, {changes} changes",
                runs.len()
            );
            assert!(
                runs.windows(2)
                    .all(|w| (w[0].style, w[0].error) != (w[1].style, w[1].error))
            );
        }
    }
}
