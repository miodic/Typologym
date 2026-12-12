use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::num::NonZeroU32;

use crate::article::FENCE;
use crate::{
    Article, Block, Header, HeadingLevel, InvalidValue, Lang, Qid, Revision, Span, TopicId,
    is_canonical_decimal,
};

const KEYS: [&str; 7] = [
    "title", "qid", "lang", "topic", "revision", "url", "license",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    line: NonZeroU32,
    kind: ParseErrorKind,
}

impl ParseError {
    #[must_use]
    pub const fn line(&self) -> NonZeroU32 {
        self.line
    }

    #[must_use]
    pub const fn kind(&self) -> &ParseErrorKind {
        &self.kind
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.kind)
    }
}

impl core::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseErrorKind {
    MissingNewline,
    HeaderKey {
        expected: &'static str,
        found: Option<String>,
    },
    InvalidValue(InvalidValue),
    BlankLineExpected,
    BlockExpected,
    UnclosedSkip,
    EmptySkip,
    EmptyHeading,
    UnescapedAtStart(char),
    Unescaped(char),
    InvalidEscape(Option<char>),
    UnclosedMath,
    UnclosedShown,
    EmptySpan,
    AdjacentSpans,
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingNewline => f.write_str("the file does not end with a newline"),
            Self::HeaderKey { expected, found } => {
                write!(f, "expected the header line `{expected}: <value>`, found ")?;
                match found.as_deref() {
                    None => f.write_str("the end of the file"),
                    Some("") => f.write_str("a blank line"),
                    Some(found) => write!(f, "`{found}`"),
                }
            }
            Self::InvalidValue(invalid) => fmt::Display::fmt(invalid, f),
            Self::BlankLineExpected => f.write_str("expected a blank line after the block above"),
            Self::BlockExpected => {
                f.write_str("expected a block, found a blank line or the end of the file")
            }
            Self::UnclosedSkip => {
                f.write_str("the skip block that opens here has no closing `~~~`")
            }
            Self::EmptySkip => f.write_str("the skip block is empty"),
            Self::EmptyHeading => f.write_str("the heading is empty"),
            Self::UnescapedAtStart(ch) => {
                write!(
                    f,
                    "a paragraph that starts with `{ch}` needs the escape `\\{ch}`"
                )
            }
            Self::Unescaped(ch) => write!(f, "`{ch}` needs the escape `\\{ch}` here"),
            Self::InvalidEscape(Some(ch)) => write!(f, "`\\{ch}` is not an escape here"),
            Self::InvalidEscape(None) => f.write_str("the line ends with a lone backslash"),
            Self::UnclosedMath => f.write_str("the math that opens with `$` has no closing `$`"),
            Self::UnclosedShown => {
                f.write_str("the shown text that opens with `{` has no closing `}`")
            }
            Self::EmptySpan => f.write_str("the line holds an empty span"),
            Self::AdjacentSpans => f.write_str("two spans of the same kind follow each other"),
        }
    }
}

pub fn parse(src: &str) -> Result<Article, ParseError> {
    let mut lines = Lines::new(src);
    let header = header(&mut lines)?;
    let mut blocks = Vec::new();
    while let Some((number, line)) = lines.next().transpose()? {
        if !line.is_empty() {
            return Err(ParseError::new(number, ParseErrorKind::BlankLineExpected));
        }
        match lines.next().transpose()? {
            Some((number, line)) if !line.is_empty() => {
                blocks.push(block(&mut lines, number, line)?);
            }
            Some((number, _)) => {
                return Err(ParseError::new(number, ParseErrorKind::BlockExpected));
            }
            None => {
                return Err(ParseError::new(lines.number, ParseErrorKind::BlockExpected));
            }
        }
    }
    Ok(Article { header, blocks })
}

pub fn parse_header(src: &str) -> Result<Header, ParseError> {
    header(&mut Lines::new(src))
}

pub fn write(article: &Article, out: &mut impl fmt::Write) -> fmt::Result {
    let article = article.canonical();
    let header = &article.header;
    writeln!(out, "title: {}", header.title)?;
    writeln!(out, "qid: {}", header.qid)?;
    writeln!(out, "lang: {}", header.lang)?;
    writeln!(out, "topic: {}", header.topic)?;
    writeln!(out, "revision: {}", header.revision)?;
    writeln!(out, "url: {}", header.url)?;
    writeln!(out, "license: {}", header.license)?;
    for block in &article.blocks {
        out.write_char('\n')?;
        match block {
            Block::Heading { level, text } => {
                let marker = match level {
                    HeadingLevel::Section => "#",
                    HeadingLevel::Subsection => "##",
                };
                writeln!(out, "{marker} {text}")?;
            }
            Block::Paragraph(spans) => {
                for (idx, span) in spans.iter().enumerate() {
                    match span {
                        Span::Text(text) => write_escaped(out, text, idx == 0)?,
                        Span::Math(latex) => write!(out, "${latex}$")?,
                        Span::Shown(text) => {
                            out.write_char('{')?;
                            write_escaped(out, text, false)?;
                            out.write_char('}')?;
                        }
                    }
                }
                out.write_char('\n')?;
            }
            Block::Skip(text) => writeln!(out, "{FENCE}\n{text}\n{FENCE}")?,
        }
    }
    Ok(())
}

fn write_escaped(out: &mut impl fmt::Write, text: &str, line_start: bool) -> fmt::Result {
    for (idx, ch) in text.chars().enumerate() {
        let at_start = line_start && idx == 0 && matches!(ch, '#' | '~');
        if at_start || matches!(ch, '$' | '{' | '}' | '\\') {
            out.write_char('\\')?;
        }
        out.write_char(ch)?;
    }
    Ok(())
}

impl ParseError {
    const fn new(line: NonZeroU32, kind: ParseErrorKind) -> Self {
        Self { line, kind }
    }
}

struct Lines<'a> {
    rest: &'a str,
    number: NonZeroU32,
}

impl<'a> Lines<'a> {
    const fn new(src: &'a str) -> Self {
        Self {
            rest: src,
            number: NonZeroU32::MIN,
        }
    }

    fn next(&mut self) -> Option<Result<(NonZeroU32, &'a str), ParseError>> {
        if self.rest.is_empty() {
            return None;
        }
        let number = self.number;
        let Some((line, rest)) = self.rest.split_once('\n') else {
            return Some(Err(ParseError::new(number, ParseErrorKind::MissingNewline)));
        };
        self.rest = rest;
        self.number = number.saturating_add(1);
        Some(Ok((number, line)))
    }
}

fn header(lines: &mut Lines<'_>) -> Result<Header, ParseError> {
    let mut values = [("", NonZeroU32::MIN); KEYS.len()];
    for (key, slot) in KEYS.into_iter().zip(&mut values) {
        let wrong_key = |number, found: Option<&str>| {
            ParseError::new(
                number,
                ParseErrorKind::HeaderKey {
                    expected: key,
                    found: found.map(String::from),
                },
            )
        };
        let end = lines.number;
        let (number, line) = lines.next().ok_or_else(|| wrong_key(end, None))??;
        let value = line
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(": "))
            .ok_or_else(|| {
                let found = line.split_once(": ").map_or(line, |(found, _)| found);
                wrong_key(number, Some(found))
            })?;
        *slot = (value, number);
    }
    let [title, qid, lang, topic, revision, url, license] = values;
    Ok(Header {
        title: String::from(title.0),
        qid: value(qid, str::parse::<Qid>)?,
        lang: value(lang, str::parse::<Lang>)?,
        topic: value(topic, str::parse::<TopicId>)?,
        revision: value(revision, parse_revision)?,
        url: String::from(url.0),
        license: String::from(license.0),
    })
}

fn value<T>(
    (src, number): (&str, NonZeroU32),
    parse: impl FnOnce(&str) -> Result<T, InvalidValue>,
) -> Result<T, ParseError> {
    parse(src).map_err(|invalid| ParseError::new(number, ParseErrorKind::InvalidValue(invalid)))
}

fn parse_revision(src: &str) -> Result<Revision, InvalidValue> {
    let invalid = || InvalidValue::new("revision id", src);
    if !is_canonical_decimal(src) {
        return Err(invalid());
    }
    src.parse::<u64>().map(Revision).map_err(|_| invalid())
}

fn block(lines: &mut Lines<'_>, number: NonZeroU32, line: &str) -> Result<Block, ParseError> {
    let error = |kind| ParseError::new(number, kind);
    if line == FENCE {
        let mut text = String::new();
        let mut first = true;
        loop {
            let (_, inner) = lines
                .next()
                .transpose()?
                .ok_or_else(|| error(ParseErrorKind::UnclosedSkip))?;
            if inner == FENCE {
                break;
            }
            if !first {
                text.push('\n');
            }
            text.push_str(inner);
            first = false;
        }
        if text.is_empty() {
            return Err(error(ParseErrorKind::EmptySkip));
        }
        return Ok(Block::Skip(text));
    }
    let heading = line
        .strip_prefix("## ")
        .map(|text| (HeadingLevel::Subsection, text))
        .or_else(|| {
            line.strip_prefix("# ")
                .map(|text| (HeadingLevel::Section, text))
        });
    if let Some((level, text)) = heading {
        if text.is_empty() {
            return Err(error(ParseErrorKind::EmptyHeading));
        }
        return Ok(Block::Heading {
            level,
            text: String::from(text),
        });
    }
    match line.chars().next() {
        Some(ch @ ('#' | '~')) => Err(error(ParseErrorKind::UnescapedAtStart(ch))),
        _ => spans(line).map(Block::Paragraph).map_err(error),
    }
}

fn spans(line: &str) -> Result<Vec<Span>, ParseErrorKind> {
    let mut spans = Vec::new();
    let mut text = String::new();
    let mut chars = line.chars();
    let mut at_start = true;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some(escaped @ ('$' | '{' | '}' | '\\')) => text.push(escaped),
                Some(escaped @ ('#' | '~')) if at_start => text.push(escaped),
                other => return Err(ParseErrorKind::InvalidEscape(other)),
            },
            '$' => {
                flush(&mut spans, &mut text);
                let mut latex = String::new();
                loop {
                    match chars.next() {
                        None => return Err(ParseErrorKind::UnclosedMath),
                        Some('$') if !latex.ends_with('\\') => break,
                        Some(inner) => latex.push(inner),
                    }
                }
                push_closed(&mut spans, Span::Math(latex))?;
            }
            '{' => {
                flush(&mut spans, &mut text);
                let mut shown = String::new();
                loop {
                    match chars.next() {
                        None => return Err(ParseErrorKind::UnclosedShown),
                        Some('}') => break,
                        Some('\\') => match chars.next() {
                            Some(escaped @ ('$' | '{' | '}' | '\\')) => shown.push(escaped),
                            other => return Err(ParseErrorKind::InvalidEscape(other)),
                        },
                        Some(unescaped @ ('$' | '{')) => {
                            return Err(ParseErrorKind::Unescaped(unescaped));
                        }
                        Some(inner) => shown.push(inner),
                    }
                }
                push_closed(&mut spans, Span::Shown(shown))?;
            }
            '}' => return Err(ParseErrorKind::Unescaped('}')),
            other => text.push(other),
        }
        at_start = false;
    }
    flush(&mut spans, &mut text);
    Ok(spans)
}

fn flush(spans: &mut Vec<Span>, text: &mut String) {
    if !text.is_empty() {
        spans.push(Span::Text(core::mem::take(text)));
    }
}

fn push_closed(spans: &mut Vec<Span>, span: Span) -> Result<(), ParseErrorKind> {
    let (Span::Math(inner) | Span::Shown(inner) | Span::Text(inner)) = &span;
    if inner.is_empty() {
        return Err(ParseErrorKind::EmptySpan);
    }
    if spans
        .last()
        .is_some_and(|last| core::mem::discriminant(last) == core::mem::discriminant(&span))
    {
        return Err(ParseErrorKind::AdjacentSpans);
    }
    spans.push(span);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;

    const HEADER: &str = "title: Photosynthesis\nqid: Q11982\nlang: en\ntopic: biology\nrevision: 1234\nurl: https://en.wikipedia.org/wiki/Photosynthesis\nlicense: CC BY-SA 4.0\n";

    fn header() -> Header {
        Header {
            title: "Photosynthesis".to_string(),
            qid: "Q11982".parse().unwrap(),
            lang: Lang::En,
            topic: "biology".parse().unwrap(),
            revision: Revision::from(1234),
            url: "https://en.wikipedia.org/wiki/Photosynthesis".to_string(),
            license: "CC BY-SA 4.0".to_string(),
        }
    }

    fn article(blocks: Vec<Block>) -> Article {
        Article {
            header: header(),
            blocks,
        }
    }

    fn text(s: &str) -> Span {
        Span::Text(s.to_string())
    }

    fn math(s: &str) -> Span {
        Span::Math(s.to_string())
    }

    fn shown(s: &str) -> Span {
        Span::Shown(s.to_string())
    }

    fn heading(level: HeadingLevel, s: &str) -> Block {
        Block::Heading {
            level,
            text: s.to_string(),
        }
    }

    fn skip(s: &str) -> Block {
        Block::Skip(s.to_string())
    }

    fn written(article: &Article) -> String {
        let mut out = String::new();
        write(article, &mut out).unwrap();
        out
    }

    #[test]
    fn round_trip() {
        let mut odd_header = article(vec![]);
        odd_header.header.title = "A\ntitle: with a colon".to_string();
        odd_header.header.license = String::new();
        let cases = [
            article(vec![]),
            odd_header,
            article(vec![
                Block::Paragraph(vec![text("Intro "), math("x^2"), text(" and "), shown("ω")]),
                heading(HeadingLevel::Section, "Section"),
                heading(HeadingLevel::Subsection, "Sub"),
                heading(HeadingLevel::Section, "# Not a subsection"),
                heading(HeadingLevel::Subsection, "## deep"),
                skip("fn main() {\n\n    println!(\"$\");\n}\n"),
                Block::Paragraph(vec![shown("{a} $b$ \\c"), text("end")]),
            ]),
            article(vec![
                Block::Paragraph(vec![text("cost $5 {braces} back\\slash \\$ done")]),
                Block::Paragraph(vec![text("# not a heading")]),
                Block::Paragraph(vec![text("## nor this")]),
                Block::Paragraph(vec![text("#hash")]),
                Block::Paragraph(vec![text("~~~")]),
                Block::Paragraph(vec![text("~tilde # and ~ inside")]),
                Block::Paragraph(vec![text(" ")]),
                Block::Paragraph(vec![math("a"), text("# after math")]),
                Block::Paragraph(vec![shown("~"), text("~")]),
            ]),
            article(vec![Block::Paragraph(vec![
                math(r"\$ x \{ y \} \frac{a}{b}"),
                text(" "),
                math(r"a\\"),
                text(" "),
                math("a$b$"),
                text(" "),
                math("trailing\\"),
                text(" "),
                math("$"),
                text(" "),
                math(r"\\$"),
            ])]),
            article(vec![
                Block::Paragraph(vec![text("a"), text("b"), shown("c"), shown("d")]),
                Block::Paragraph(vec![math(r"\alpha"), math("b")]),
                Block::Paragraph(vec![text("a"), math(""), text("b"), shown("")]),
                Block::Paragraph(vec![]),
                Block::Paragraph(vec![text(""), shown(""), math("")]),
                Block::Paragraph(vec![text("line\nbreak"), math("x\ny"), shown("p\nq")]),
                heading(HeadingLevel::Section, "two\nlines"),
                heading(HeadingLevel::Subsection, ""),
                heading(HeadingLevel::Section, "\n"),
                skip("~~~\ncode\n~~~"),
                skip(""),
                skip("\n"),
            ]),
        ];
        for case in cases {
            let canonical = case.canonical();
            assert_eq!(canonical.canonical(), canonical, "canonical is idempotent");
            let src = written(&case);
            assert_eq!(parse(&src), Ok(canonical), "source:\n{src}");
        }
    }

    #[test]
    fn write_is_canonical() {
        let sources = [
            HEADER.to_string(),
            alloc::format!("{HEADER}\nOne paragraph.\n"),
            alloc::format!(
                "{HEADER}\nIntro with $x^2 \\$ \\{{ y \\}}$ and {{ω}} and \\$ \\{{ \\}} \\\\.\n\n# Section\n\n## Subsection\n\n~~~\ncode\n\n  more\n~~~\n\n\\# hash\n\n\\~ tilde\n\n$a\\\\ $ {{x}}\n"
            ),
        ];
        for src in sources {
            let article = parse(&src).unwrap();
            assert_eq!(written(&article), src);
        }
    }

    #[test]
    fn errors_name_the_line() {
        use ParseErrorKind as K;
        let invalid = |expected, found: &str| K::InvalidValue(InvalidValue::new(expected, found));
        let body = |b: &str| alloc::format!("{HEADER}{b}");
        let key = |expected, found: Option<&str>| K::HeaderKey {
            expected,
            found: found.map(String::from),
        };
        let cases: Vec<(String, u32, ParseErrorKind)> = vec![
            (String::new(), 1, key("title", None)),
            ("title: x".to_string(), 1, K::MissingNewline),
            ("titel: x\n".to_string(), 1, key("title", Some("titel"))),
            ("title:x\n".to_string(), 1, key("title", Some("title:x"))),
            ("title: x\nqid: Q1\n".to_string(), 3, key("lang", None)),
            (
                HEADER.replace("Q11982", "Q0"),
                2,
                invalid("Wikidata id", "Q0"),
            ),
            (
                HEADER.replace("lang: en", "lang: fr"),
                3,
                invalid("language", "fr"),
            ),
            (
                HEADER.replace("biology", "Art"),
                4,
                invalid(
                    "topic id of 1 to 32 lowercase ASCII letters, digits, and `-`",
                    "Art",
                ),
            ),
            (
                HEADER.replace("1234", "01234"),
                5,
                invalid("revision id", "01234"),
            ),
            (
                HEADER.replace("1234", "-1"),
                5,
                invalid("revision id", "-1"),
            ),
            (body("Text\n"), 8, K::BlankLineExpected),
            (body("\nA\nB\n"), 10, K::BlankLineExpected),
            (body("\n"), 9, K::BlockExpected),
            (body("\n\nA\n"), 9, K::BlockExpected),
            (body("\nA\n\n"), 11, K::BlockExpected),
            (body("\nA"), 9, K::MissingNewline),
            (body("\n~~~\ncode\n"), 9, K::UnclosedSkip),
            (body("\nA\n\n~~~\n~~~\n"), 11, K::EmptySkip),
            (body("\n~~~\n\n~~~\n"), 9, K::EmptySkip),
            (body("\n# \n"), 9, K::EmptyHeading),
            (body("\n### Deep\n"), 9, K::UnescapedAtStart('#')),
            (body("\n#tag\n"), 9, K::UnescapedAtStart('#')),
            (body("\n~~\n"), 9, K::UnescapedAtStart('~')),
            (body("\na } b\n"), 9, K::Unescaped('}')),
            (body("\n{a $ b}\n"), 9, K::Unescaped('$')),
            (body("\n{a { b}\n"), 9, K::Unescaped('{')),
            (body("\na \\q\n"), 9, K::InvalidEscape(Some('q'))),
            (body("\na \\#\n"), 9, K::InvalidEscape(Some('#'))),
            (body("\n{\\#}\n"), 9, K::InvalidEscape(Some('#'))),
            (body("\na \\\n"), 9, K::InvalidEscape(None)),
            (body("\na $x\n"), 9, K::UnclosedMath),
            (body("\na $x\\$\n"), 9, K::UnclosedMath),
            (body("\na {x\n"), 9, K::UnclosedShown),
            (body("\na $$ b\n"), 9, K::EmptySpan),
            (body("\na {} b\n"), 9, K::EmptySpan),
            (body("\n$a$$b$\n"), 9, K::AdjacentSpans),
            (body("\n{a}{b}\n"), 9, K::AdjacentSpans),
        ];
        for (src, line, kind) in cases {
            let error = parse(&src).unwrap_err();
            assert_eq!(
                (error.line().get(), error.kind()),
                (line, &kind),
                "source:\n{src}"
            );
            assert!(
                error
                    .to_string()
                    .starts_with(&alloc::format!("line {line}: "))
            );
        }
    }

    #[test]
    fn header_key_names_what_it_found() {
        for (src, message) in [
            (
                "titel: x\n",
                "line 1: expected the header line `title: <value>`, found `titel`",
            ),
            (
                "\n",
                "line 1: expected the header line `title: <value>`, found a blank line",
            ),
            (
                "title: x\nqid: Q1\n",
                "line 3: expected the header line `lang: <value>`, found the end of the file",
            ),
        ] {
            assert_eq!(parse(src).unwrap_err().to_string(), message);
        }
    }

    #[test]
    fn header_only() {
        let src = alloc::format!("{HEADER}\n{{unclosed\n");
        assert_eq!(parse_header(&src), Ok(header()));
        assert_eq!(parse(&src).unwrap_err().line().get(), 9);
    }
}
