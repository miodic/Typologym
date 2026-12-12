//! A Python tokenizer for the editor's highlighting: one line at a time, with the state a triple-quoted string carries to the next line.
//!
//! It colours, it does not parse: any input yields spans that cover the line exactly once, in order.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

/// What the tokenizer is inside of at the start of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LineState {
    #[default]
    Code,
    /// Inside a triple-quoted string opened with `"""` or `'''`.
    Triple { quote: Quote },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quote {
    Single,
    Double,
}

impl Quote {
    const fn byte(self) -> u8 {
        match self {
            Self::Single => b'\'',
            Self::Double => b'"',
        }
    }

    const fn of(byte: u8) -> Option<Self> {
        match byte {
            b'\'' => Some(Self::Single),
            b'"' => Some(Self::Double),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Plain,
    Keyword,
    Builtin,
    Str,
    Number,
    Comment,
    Operator,
    /// The name a `def` or `class` introduces.
    Function,
}

impl Kind {
    /// The CSS class of the kind, `None` for plain text.
    pub(crate) const fn class(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::Keyword => Some("hl-k"),
            Self::Builtin => Some("hl-b"),
            Self::Str => Some("hl-s"),
            Self::Number => Some("hl-n"),
            Self::Comment => Some("hl-c"),
            Self::Operator => Some("hl-o"),
            Self::Function => Some("hl-f"),
        }
    }
}

/// A run of one kind, as a byte range of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

const BUILTINS: &[&str] = &[
    "abs",
    "all",
    "any",
    "bin",
    "bool",
    "chr",
    "dict",
    "divmod",
    "enumerate",
    "filter",
    "float",
    "format",
    "frozenset",
    "hex",
    "int",
    "isinstance",
    "iter",
    "len",
    "list",
    "map",
    "max",
    "min",
    "next",
    "oct",
    "ord",
    "pow",
    "print",
    "range",
    "repr",
    "reversed",
    "round",
    "set",
    "slice",
    "sorted",
    "str",
    "sum",
    "tuple",
    "type",
    "zip",
    "self",
    "ArithmeticError",
    "Exception",
    "IndexError",
    "KeyError",
    "TypeError",
    "ValueError",
    "ZeroDivisionError",
];

const STRING_PREFIXES: &[&str] = &["r", "u", "b", "f", "br", "rb", "fr", "rf"];

const fn is_operator(byte: u8) -> bool {
    matches!(
        byte,
        b'+' | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'='
            | b'<'
            | b'>'
            | b'!'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b'@'
    )
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch.is_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

/// Appends the spans of `line`, which holds no `\n`, to `out`, and returns the state at the start of the next line.
///
/// Neighbouring spans of one kind merge, so `out` gains at most one span per change of kind.
pub(crate) fn tokenize(line: &str, state: LineState, out: &mut Vec<Span>) -> LineState {
    let bytes = line.as_bytes();
    let mut push = |kind: Kind, start: usize, end: usize| {
        if start == end {
            return;
        }
        match out.last_mut() {
            Some(last) if last.kind == kind && last.end == start => last.end = end,
            _ => out.push(Span { kind, start, end }),
        }
    };
    let mut i = 0;
    if let LineState::Triple { quote } = state {
        let (end, next) = triple_end(bytes, 0, quote);
        push(Kind::Str, 0, end);
        if next != LineState::Code {
            return next;
        }
        i = end;
    }
    let mut names_def = false;
    while let Some(&byte) = bytes.get(i) {
        let start = i;
        if let Some(quote) = Quote::of(byte) {
            let (end, next) = string_end(bytes, i, quote);
            push(Kind::Str, start, end);
            if next != LineState::Code {
                return next;
            }
            i = end;
        } else if byte == b'#' {
            push(Kind::Comment, start, bytes.len());
            return LineState::Code;
        } else if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            i = number_end(bytes, i);
            push(Kind::Number, start, i);
        } else if is_operator(byte) {
            i += 1;
            push(Kind::Operator, start, i);
        } else {
            let ch = line
                .get(i..)
                .and_then(|rest| rest.chars().next())
                .unwrap_or(' ');
            if is_ident_start(ch) {
                let end = line
                    .get(i..)
                    .and_then(|rest| {
                        rest.char_indices()
                            .find(|&(_, c)| !is_ident_continue(c))
                            .map(|(at, _)| i + at)
                    })
                    .unwrap_or(bytes.len());
                let word = line.get(start..end).unwrap_or_default();
                let opens_string = bytes.get(end).copied().and_then(Quote::of);
                if let Some(quote) = opens_string
                    && STRING_PREFIXES.iter().any(|p| p.eq_ignore_ascii_case(word))
                {
                    let (end, next) = string_end(bytes, end, quote);
                    push(Kind::Str, start, end);
                    if next != LineState::Code {
                        return next;
                    }
                    i = end;
                    names_def = false;
                    continue;
                }
                let kind = if names_def {
                    Kind::Function
                } else if KEYWORDS.contains(&word) {
                    Kind::Keyword
                } else if BUILTINS.contains(&word) {
                    Kind::Builtin
                } else {
                    Kind::Plain
                };
                names_def = word == "def" || word == "class";
                push(kind, start, end);
                i = end;
                continue;
            }
            i += ch.len_utf8();
            push(Kind::Plain, start, i);
            if !ch.is_whitespace() {
                names_def = false;
            }
            continue;
        }
        names_def = false;
    }
    LineState::Code
}

/// The end of the string whose opening quote sits at `at`, and the state after it.
fn string_end(bytes: &[u8], at: usize, quote: Quote) -> (usize, LineState) {
    let q = quote.byte();
    if bytes.get(at + 1) == Some(&q) && bytes.get(at + 2) == Some(&q) {
        return triple_end(bytes, at + 3, quote);
    }
    let mut i = at + 1;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'\\' => i += 2,
            b if b == q => return (i + 1, LineState::Code),
            _ => i += 1,
        }
    }
    (bytes.len(), LineState::Code)
}

/// The end of a triple-quoted string's body that starts at `from`, or the end of the line when it goes on.
fn triple_end(bytes: &[u8], from: usize, quote: Quote) -> (usize, LineState) {
    let q = quote.byte();
    let mut i = from;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'\\' {
            i += 2;
        } else if byte == q && bytes.get(i + 1) == Some(&q) && bytes.get(i + 2) == Some(&q) {
            return (i + 3, LineState::Code);
        } else {
            i += 1;
        }
    }
    (bytes.len(), LineState::Triple { quote })
}

fn number_end(bytes: &[u8], at: usize) -> usize {
    let radix = bytes.get(at) == Some(&b'0')
        && bytes
            .get(at + 1)
            .is_some_and(|b| matches!(b, b'x' | b'X' | b'o' | b'O' | b'b' | b'B'));
    let mut i = at;
    while let Some(&byte) = bytes.get(i) {
        let exponent_sign = !radix
            && matches!(byte, b'+' | b'-')
            && i > at
            && bytes.get(i - 1).is_some_and(|b| matches!(b, b'e' | b'E'));
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || exponent_sign {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Appends `line` as HTML, one `<span>` per span that has a class, with `&`, `<`, and `>` escaped.
pub(crate) fn push_html(line: &str, spans: &[Span], out: &mut String) {
    for span in spans {
        let text = line.get(span.start..span.end).unwrap_or_default();
        match span.kind.class() {
            Some(class) => {
                out.push_str("<span class=\"");
                out.push_str(class);
                out.push_str("\">");
                push_escaped(text, out);
                out.push_str("</span>");
            }
            None => push_escaped(text, out),
        }
    }
}

fn push_escaped(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

/// One line of the source, with the state it starts in, which is what its highlighting depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) state: LineState,
}

/// The lines of `source`, split at `\n`, so a source that ends in `\n` ends in an empty line.
pub(crate) fn lines(source: &str) -> Vec<Line> {
    let mut spans = Vec::new();
    let mut state = LineState::Code;
    source
        .split('\n')
        .map(|text| {
            let line = Line {
                text: String::from(text),
                state,
            };
            spans.clear();
            state = tokenize(text, state, &mut spans);
            line
        })
        .collect()
}

/// The smallest middle run that differs between two line lists: `old[at..at + remove]` becomes `new[insert]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Splice {
    pub(crate) at: usize,
    pub(crate) remove: usize,
    pub(crate) insert: Range<usize>,
}

pub(crate) fn splice(old: &[Line], new: &[Line]) -> Splice {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    Splice {
        at: prefix,
        remove: old.len() - prefix - suffix,
        insert: prefix..new.len() - suffix,
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    /// The line as `kind:text` pieces, plain text bare, for a compact table.
    fn pieces(line: &str, state: LineState) -> (Vec<String>, LineState) {
        let mut spans = Vec::new();
        let next = tokenize(line, state, &mut spans);
        let mut at = 0;
        let shown = spans
            .iter()
            .map(|s| {
                assert_eq!(s.start, at, "spans cover {line:?} in order");
                at = s.end;
                let text = &line[s.start..s.end];
                match s.kind {
                    Kind::Plain => String::from(text),
                    Kind::Keyword => format!("k:{text}"),
                    Kind::Builtin => format!("b:{text}"),
                    Kind::Str => format!("s:{text}"),
                    Kind::Number => format!("n:{text}"),
                    Kind::Comment => format!("c:{text}"),
                    Kind::Operator => format!("o:{text}"),
                    Kind::Function => format!("f:{text}"),
                }
            })
            .collect();
        assert_eq!(at, line.len(), "spans cover all of {line:?}");
        (shown, next)
    }

    #[test]
    fn tokens_per_line() {
        let rows: &[(&str, &[&str])] = &[
            (
                "def circle_area(radius):",
                &["k:def", " ", "f:circle_area", "(radius):"],
            ),
            ("class Foo:", &["k:class", " ", "f:Foo", ":"]),
            (
                "    return math.pi * radius ** 2",
                &[
                    "    ",
                    "k:return",
                    " math.pi ",
                    "o:*",
                    " radius ",
                    "o:**",
                    " ",
                    "n:2",
                ],
            ),
            (
                "if n <= 1 and not done: pass",
                &[
                    "k:if", " n ", "o:<=", " ", "n:1", " ", "k:and", " ", "k:not", " done: ",
                    "k:pass",
                ],
            ),
            (
                "x = len(xs) + sum(xs)",
                &[
                    "x ", "o:=", " ", "b:len", "(xs) ", "o:+", " ", "b:sum", "(xs)",
                ],
            ),
            ("lengths = 3", &["lengths ", "o:=", " ", "n:3"]),
            (
                "x = 'a#b' # note",
                &["x ", "o:=", " ", "s:'a#b'", " ", "c:# note"],
            ),
            ("s = \"it's\"", &["s ", "o:=", " ", "s:\"it's\""]),
            ("s = 'a\\'b'", &["s ", "o:=", " ", "s:'a\\'b'"]),
            (
                "p = r'\\d+' + f\"{x}\"",
                &["p ", "o:=", " ", "s:r'\\d+'", " ", "o:+", " ", "s:f\"{x}\""],
            ),
            (
                "b = Rb'x' + rf'y' + br\"z\"",
                &[
                    "b ",
                    "o:=",
                    " ",
                    "s:Rb'x'",
                    " ",
                    "o:+",
                    " ",
                    "s:rf'y'",
                    " ",
                    "o:+",
                    " ",
                    "s:br\"z\"",
                ],
            ),
            (
                "t = '''one''' + 2",
                &["t ", "o:=", " ", "s:'''one'''", " ", "o:+", " ", "n:2"],
            ),
            ("u = 'open", &["u ", "o:=", " ", "s:'open"]),
            (
                "e = '\\ä' + 1",
                &["e ", "o:=", " ", "s:'\\ä'", " ", "o:+", " ", "n:1"],
            ),
            ("w = 'ends in \\", &["w ", "o:=", " ", "s:'ends in \\"]),
            (
                "n = 0x1F + 1_000 + 3.14 + .5 + 1e-9 + 2E+3 + 7j + 0b10",
                &[
                    "n ", "o:=", " ", "n:0x1F", " ", "o:+", " ", "n:1_000", " ", "o:+", " ",
                    "n:3.14", " ", "o:+", " ", "n:.5", " ", "o:+", " ", "n:1e-9", " ", "o:+", " ",
                    "n:2E+3", " ", "o:+", " ", "n:7j", " ", "o:+", " ", "n:0b10",
                ],
            ),
            ("a = 0x1e-2", &["a ", "o:=", " ", "n:0x1e", "o:-", "n:2"]),
            ("v2 = x1", &["v2 ", "o:=", " x1"]),
            (
                "größe = 'Ä' # ä",
                &["größe ", "o:=", " ", "s:'Ä'", " ", "c:# ä"],
            ),
            (
                "return None, True, False",
                &["k:return", " ", "k:None", ", ", "k:True", ", ", "k:False"],
            ),
            ("# only a comment", &["c:# only a comment"]),
            ("", &[]),
            (
                "x = 1 < 2",
                &["x ", "o:=", " ", "n:1", " ", "o:<", " ", "n:2"],
            ),
        ];
        for &(line, want) in rows {
            let (got, next) = pieces(line, LineState::Code);
            assert_eq!(got, want, "{line:?}");
            assert_eq!(next, LineState::Code, "{line:?}");
        }
    }

    #[test]
    fn triple_quotes_span_lines() {
        let lines = [
            (
                "s = \"\"\"first # not a comment",
                &["s ", "o:=", " ", "s:\"\"\"first # not a comment"][..],
            ),
            ("middle ''' still", &["s:middle ''' still"][..]),
            (
                "end\"\"\" + 'x'",
                &["s:end\"\"\"", " ", "o:+", " ", "s:'x'"][..],
            ),
            (
                "doc = r'''raw \\'''",
                &["doc ", "o:=", " ", "s:r'''raw \\'''"][..],
            ),
            ("done'''", &["s:done'''"][..]),
        ];
        let states = [
            LineState::Triple {
                quote: Quote::Double,
            },
            LineState::Triple {
                quote: Quote::Double,
            },
            LineState::Code,
            LineState::Triple {
                quote: Quote::Single,
            },
            LineState::Code,
        ];
        let mut state = LineState::Code;
        for ((line, want), after) in lines.into_iter().zip(states) {
            let (got, next) = pieces(line, state);
            assert_eq!(got, want, "{line:?}");
            assert_eq!(next, after, "{line:?}");
            state = next;
        }
    }

    #[test]
    fn html_escapes() {
        let line = "if a<b and c>d: s = '&'";
        let mut spans = Vec::new();
        tokenize(line, LineState::Code, &mut spans);
        let mut html = String::new();
        push_html(line, &spans, &mut html);
        assert_eq!(
            html,
            "<span class=\"hl-k\">if</span> a<span class=\"hl-o\">&lt;</span>b <span class=\"hl-k\">and</span> c<span class=\"hl-o\">&gt;</span>d: s <span class=\"hl-o\">=</span> <span class=\"hl-s\">'&amp;'</span>"
        );
    }

    #[test]
    fn splice_touches_only_changed_lines() {
        type Row = (&'static str, &'static str, (usize, usize, Range<usize>));
        let rows: &[Row] = &[
            ("a\nb\nc", "a\nb\nc", (3, 0, 3..3)),
            ("a\nb\nc", "a\nB\nc", (1, 1, 1..2)),
            ("a\nb\nc", "a\nb\n\nc", (2, 0, 2..3)),
            ("a\nb\nc", "a\nc", (1, 1, 1..1)),
            ("a\na\na", "a\na\na\na", (3, 0, 3..4)),
            ("", "x", (0, 1, 0..1)),
            (
                "s = 1\nx = 2\ny = 3",
                "s = \"\"\"\nx = 2\ny = 3",
                (0, 3, 0..3),
            ),
        ];
        for (old, new, (at, remove, insert)) in rows {
            let want = Splice {
                at: *at,
                remove: *remove,
                insert: insert.clone(),
            };
            let (old_lines, new_lines) = (lines(old), lines(new));
            let got = splice(&old_lines, &new_lines);
            assert_eq!(got, want, "{old:?} -> {new:?}");
            let mut patched = old_lines.clone();
            patched.splice(
                got.at..got.at + got.remove,
                new_lines[got.insert].iter().cloned(),
            );
            assert_eq!(patched, new_lines, "{old:?} -> {new:?}");
        }
        assert_eq!(lines("a\n").len(), 2);
    }
}
