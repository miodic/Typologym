use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;
use core::fmt;
use core::ops::Range;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use crate::{Article, Block, Category, HeadingLevel, ParagraphIdx, Span};

const SHORT_FLOOR: usize = 200;
const LONG_TARGET: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    Text,
    Math,
    Section,
    Subsection,
    Shown,
    Skipped,
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Token {
    Type { ch: char, style: Style },
    Show { text: String, style: Style },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Wire")]
pub struct Passage {
    tokens: Vec<Token>,
    paragraph_starts: Vec<usize>,
    first_paragraph: ParagraphIdx,
}

impl Passage {
    #[must_use]
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    #[must_use]
    pub fn paragraph_starts(&self) -> &[usize] {
        &self.paragraph_starts
    }

    #[must_use]
    pub const fn first_paragraph(&self) -> ParagraphIdx {
        self.first_paragraph
    }

    #[must_use]
    pub fn typable_len(&self) -> usize {
        self.tokens
            .iter()
            .filter(|token| matches!(token, Token::Type { .. }))
            .count()
    }
}

impl Serialize for Passage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct("Passage", 3)?;
        out.serialize_field("runs", &Runs(&self.tokens))?;
        out.serialize_field("paragraph_starts", &self.paragraph_starts)?;
        out.serialize_field("first_paragraph", &self.first_paragraph)?;
        out.end()
    }
}

struct Runs<'a>(&'a [Token]);

impl Serialize for Runs<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut rest = self.0;
        serializer.collect_seq(core::iter::from_fn(move || {
            let (first, tail) = rest.split_first()?;
            match first {
                Token::Show { text, style } => {
                    rest = tail;
                    Some(RunOut {
                        style: *style,
                        typed: None,
                        show: Some(text),
                    })
                }
                Token::Type { style, .. } => {
                    let len = rest
                        .iter()
                        .position(
                            |token| !matches!(token, Token::Type { style: s, .. } if s == style),
                        )
                        .unwrap_or(rest.len());
                    let (run, tail) = rest.split_at(len);
                    rest = tail;
                    let typed = run
                        .iter()
                        .filter_map(|token| match token {
                            Token::Type { ch, .. } => Some(*ch),
                            Token::Show { .. } => None,
                        })
                        .collect();
                    Some(RunOut {
                        style: *style,
                        typed: Some(typed),
                        show: None,
                    })
                }
            }
        }))
    }
}

#[derive(Serialize)]
struct RunOut<'a> {
    style: Style,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    typed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunIn {
    style: Style,
    #[serde(rename = "type", default)]
    typed: Option<String>,
    #[serde(default)]
    show: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    runs: Vec<RunIn>,
    paragraph_starts: Vec<usize>,
    first_paragraph: ParagraphIdx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WireError {
    BothKinds { run: usize },
    NoKind { run: usize },
    EmptyRun { run: usize },
    StartsBackwards { start: usize, previous: usize },
    StartPastEnd { start: usize, tokens: usize },
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BothKinds { run } => write!(f, "run {run} has both `type` and `show`"),
            Self::NoKind { run } => write!(f, "run {run} has neither `type` nor `show`"),
            Self::EmptyRun { run } => write!(f, "run {run} has an empty `type`"),
            Self::StartsBackwards { start, previous } => {
                write!(f, "paragraph start {start} after {previous}")
            }
            Self::StartPastEnd { start, tokens } => {
                write!(f, "paragraph start {start} past {tokens} tokens")
            }
        }
    }
}

impl TryFrom<Wire> for Passage {
    type Error = WireError;

    fn try_from(wire: Wire) -> Result<Self, Self::Error> {
        let mut tokens = Vec::with_capacity(wire.runs.len());
        for (run, RunIn { style, typed, show }) in wire.runs.into_iter().enumerate() {
            match (typed, show) {
                (Some(typed), None) => {
                    if typed.is_empty() {
                        return Err(WireError::EmptyRun { run });
                    }
                    tokens.extend(typed.chars().map(|ch| Token::Type { ch, style }));
                }
                (None, Some(text)) => tokens.push(Token::Show { text, style }),
                (Some(_), Some(_)) => return Err(WireError::BothKinds { run }),
                (None, None) => return Err(WireError::NoKind { run }),
            }
        }
        let starts = &wire.paragraph_starts;
        if let Some(&[previous, start]) = starts.array_windows().find(|&&[a, b]| a > b) {
            return Err(WireError::StartsBackwards { start, previous });
        }
        if let Some(&start) = starts.last().filter(|&&last| last > tokens.len()) {
            return Err(WireError::StartPastEnd {
                start,
                tokens: tokens.len(),
            });
        }
        Ok(Self {
            tokens,
            paragraph_starts: wire.paragraph_starts,
            first_paragraph: wire.first_paragraph,
        })
    }
}

impl Article {
    pub fn categories(&self) -> impl Iterator<Item = Category> {
        Category::ALL
            .into_iter()
            .filter(|&category| self.range(category).is_some())
    }

    #[must_use]
    pub fn passage(&self, category: Category) -> Option<Passage> {
        let range = self.range(category)?;
        let first = paragraphs(self.blocks.get(..range.start)?);
        Some(build(self.blocks.get(range)?, ParagraphIdx::from(first)))
    }

    #[must_use]
    pub fn marathon_from(&self, paragraph: ParagraphIdx) -> Option<Passage> {
        let start = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, Block::Paragraph(_)))
            .nth(usize::try_from(paragraph.get()).ok()?)?
            .0;
        Some(build(self.blocks.get(start..)?, paragraph))
    }

    #[must_use]
    pub fn paragraph_count(&self) -> u32 {
        paragraphs(&self.blocks)
    }

    fn range(&self, category: Category) -> Option<Range<usize>> {
        let all = 0..self.blocks.len();
        let intro = 0..self
            .blocks
            .iter()
            .position(|block| matches!(block, Block::Heading { .. }))
            .unwrap_or(self.blocks.len());
        let short = || {
            let first = self
                .blocks
                .get(intro.clone())?
                .iter()
                .position(|block| matches!(block, Block::Paragraph(_)))?;
            let range = first..first + 1;
            (self.typable(range.clone()) >= SHORT_FLOOR).then_some(range)
        };
        match category {
            Category::Short => short(),
            Category::Medium => {
                let medium = self.typable(intro.clone());
                let equals_short = short().is_some_and(|short| self.typable(short) == medium);
                (medium > 0 && !equals_short).then_some(intro)
            }
            Category::Long => {
                let medium = self.typable(intro.clone());
                if medium > LONG_TARGET {
                    return None;
                }
                let section_ends = self
                    .blocks
                    .iter()
                    .enumerate()
                    .skip(intro.end + 1)
                    .filter(|(_, block)| {
                        matches!(
                            block,
                            Block::Heading {
                                level: HeadingLevel::Section,
                                ..
                            }
                        )
                    })
                    .map(|(idx, _)| idx)
                    .chain(core::iter::once(all.end));
                let long = section_ends
                    .map(|end| 0..end)
                    .find(|range| self.typable(range.clone()) > LONG_TARGET)?;
                let typable = self.typable(long.clone());
                (typable != medium && typable != self.typable(all)).then_some(long)
            }
            Category::Marathon => Some(all),
        }
    }

    fn typable(&self, range: Range<usize>) -> usize {
        let mut typable = 0;
        if let Some(blocks) = self.blocks.get(range) {
            walk(blocks, |piece| match piece {
                Piece::Type(..) => typable += 1,
                Piece::Show(..) | Piece::ParagraphStart => {}
            });
        }
        typable
    }
}

enum Piece<'a> {
    Type(char, Style),
    Show(Cow<'a, str>, Style),
    ParagraphStart,
}

#[derive(Debug, Clone, Copy)]
enum Item<'a> {
    Char(char, Style),
    Shown(&'a str),
}

fn paragraphs(blocks: &[Block]) -> u32 {
    let count = blocks
        .iter()
        .filter(|block| matches!(block, Block::Paragraph(_)))
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn walk<'a>(blocks: &'a [Block], mut emit: impl FnMut(Piece<'a>)) {
    let last_paragraph = blocks
        .iter()
        .rposition(|block| matches!(block, Block::Paragraph(_)));
    for (idx, block) in blocks.iter().enumerate() {
        match block {
            Block::Heading { level, text } => {
                let style = match level {
                    HeadingLevel::Section => Style::Section,
                    HeadingLevel::Subsection => Style::Subsection,
                };
                emit(Piece::Show(Cow::Borrowed(text), style));
            }
            Block::Skip(text) => emit(Piece::Show(Cow::Borrowed(text), Style::Skipped)),
            Block::Paragraph(spans) => {
                emit(Piece::ParagraphStart);
                paragraph(spans, &mut emit);
                if Some(idx) != last_paragraph {
                    emit(Piece::Type('\n', Style::Break));
                }
            }
        }
    }
}

fn paragraph<'a>(spans: &'a [Span], emit: &mut impl FnMut(Piece<'a>)) {
    let items = spans.iter().flat_map(|span| {
        let (text, style) = match span {
            Span::Text(text) => (text.as_str(), Style::Text),
            Span::Math(latex) => (latex.as_str(), Style::Math),
            Span::Shown(text) => (text.as_str(), Style::Shown),
        };
        let shown = (style == Style::Shown).then_some(Item::Shown(text));
        let chars = text
            .chars()
            .filter(move |_| style != Style::Shown)
            .map(move |ch| Item::Char(ch, style));
        shown.into_iter().chain(chars)
    });
    if !spans.iter().any(|span| matches!(span, Span::Shown(_))) {
        items.for_each(|item| emit_item(item, emit));
        return;
    }
    let items: Vec<Item<'a>> = items.collect();
    let mut groups = shown_groups(&items).into_iter().peekable();
    let mut idx = 0;
    while let Some(&item) = items.get(idx) {
        if let Some(group) = groups.next_if(|group| group.start == idx) {
            let text = items.get(group.clone()).unwrap_or_default().iter().fold(
                String::new(),
                |mut text, item| {
                    match *item {
                        Item::Char(ch, _) => text.push(ch),
                        Item::Shown(shown) => text.push_str(shown),
                    }
                    text
                },
            );
            emit(Piece::Show(Cow::Owned(text), Style::Shown));
            idx = group.end;
        } else {
            emit_item(item, emit);
            idx += 1;
        }
    }
}

fn emit_item<'a>(item: Item<'a>, emit: &mut impl FnMut(Piece<'a>)) {
    match item {
        Item::Char(ch, style) => emit(Piece::Type(ch, style)),
        Item::Shown(text) => emit(Piece::Show(Cow::Borrowed(text), Style::Shown)),
    }
}

fn shown_groups(items: &[Item<'_>]) -> Vec<Range<usize>> {
    let word =
        |item: Option<&Item<'_>>| matches!(item, Some(Item::Char(ch, _)) if ch.is_alphanumeric());
    let mut groups = Vec::new();
    let mut brackets = Vec::new();
    let mut slash = None;
    for (idx, item) in items.iter().enumerate() {
        let Item::Char(ch, Style::Text) = *item else {
            continue;
        };
        match ch {
            '[' => brackets.push(idx),
            ']' => {
                if let Some(open) = brackets.pop() {
                    groups.push(open..idx + 1);
                }
            }
            '/' => {
                let before = idx.checked_sub(1).and_then(|before| items.get(before));
                match slash {
                    Some(open) if !word(items.get(idx + 1)) => {
                        groups.push(open..idx + 1);
                        slash = None;
                    }
                    None if !word(before) => slash = Some(idx),
                    Some(_) | None => {}
                }
            }
            _ => {}
        }
    }
    groups.retain(|group| {
        items
            .get(group.clone())
            .is_some_and(|inside| inside.iter().any(|item| matches!(item, Item::Shown(_))))
    });
    groups.sort_by_key(|group| (group.start, Reverse(group.end)));
    let mut outermost: Vec<Range<usize>> = Vec::new();
    for group in groups {
        if outermost.last().is_none_or(|last| group.start >= last.end) {
            outermost.push(group);
        }
    }
    outermost
}

fn build(blocks: &[Block], first_paragraph: ParagraphIdx) -> Passage {
    let mut tokens = Vec::new();
    let mut paragraph_starts = Vec::new();
    walk(blocks, |piece| match piece {
        Piece::Type(ch, style) => tokens.push(Token::Type { ch, style }),
        Piece::Show(text, style) => tokens.push(Token::Show {
            text: text.into_owned(),
            style,
        }),
        Piece::ParagraphStart => paragraph_starts.push(tokens.len()),
    });
    Passage {
        tokens,
        paragraph_starts,
        first_paragraph,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Header, Lang, Revision};
    use alloc::string::ToString;
    use alloc::vec;

    fn article(blocks: Vec<Block>) -> Article {
        Article {
            header: Header {
                title: "Test".to_string(),
                qid: "Q1".parse().unwrap(),
                lang: Lang::En,
                topic: "physics".parse().unwrap(),
                revision: Revision::from(7),
                url: "https://example.org".to_string(),
                license: "CC BY-SA 4.0".to_string(),
            },
            blocks,
        }
    }

    fn para(len: usize) -> Block {
        Block::Paragraph(vec![Span::Text("a".repeat(len))])
    }

    fn section(text: &str) -> Block {
        Block::Heading {
            level: HeadingLevel::Section,
            text: text.to_string(),
        }
    }

    fn subsection(text: &str) -> Block {
        Block::Heading {
            level: HeadingLevel::Subsection,
            text: text.to_string(),
        }
    }

    fn categories(article: &Article) -> Vec<Category> {
        let offered: Vec<_> = article.categories().collect();
        for category in Category::ALL {
            assert_eq!(
                offered.contains(&category),
                article.passage(category).is_some(),
                "{category}"
            );
        }
        offered
    }

    #[test]
    fn short_floor() {
        let below = article(vec![para(199), para(500)]);
        assert_eq!(below.passage(Category::Short), None);
        let math = article(vec![
            Block::Paragraph(vec![
                Span::Text("a".repeat(150)),
                Span::Math("b".repeat(49)),
                Span::Shown("c".repeat(10)),
            ]),
            para(500),
        ]);
        assert_eq!(math.passage(Category::Short), None);
        let at = article(vec![para(200), para(500)]);
        let short = at.passage(Category::Short).unwrap();
        assert_eq!(short.typable_len(), 200);
        assert_eq!(short.first_paragraph(), ParagraphIdx::from(0));
        let after_skip = article(vec![Block::Skip("code".to_string()), para(300)]);
        let short = after_skip.passage(Category::Short).unwrap();
        assert!(matches!(
            short.tokens().first(),
            Some(Token::Type { ch: 'a', .. })
        ));
    }

    #[test]
    fn categories_dedup() {
        use Category::{Long, Marathon, Medium, Short};
        let cases = [
            (article(vec![]), vec![Marathon]),
            (article(vec![para(300)]), vec![Short, Marathon]),
            (article(vec![para(100)]), vec![Medium, Marathon]),
            (
                article(vec![para(300), para(10)]),
                vec![Short, Medium, Marathon],
            ),
            (
                article(vec![para(300), section("A"), para(500)]),
                vec![Short, Marathon],
            ),
            (
                article(vec![para(10_001), section("A"), para(500)]),
                vec![Short, Marathon],
            ),
            (
                article(vec![para(300), para(10_001), section("A"), para(500)]),
                vec![Short, Medium, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    section("A"),
                    para(10_000),
                    section("B"),
                    para(5),
                ]),
                vec![Short, Long, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    para(20),
                    section("A"),
                    para(10_000),
                    section("B"),
                    para(5),
                ]),
                vec![Short, Medium, Long, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    section("A"),
                    para(5),
                    section("B"),
                    para(10_000),
                ]),
                vec![Short, Marathon],
            ),
            (
                article(vec![para(300), Block::Skip("code".to_string())]),
                vec![Short, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    section("A"),
                    para(10_001),
                    section("B"),
                    Block::Skip("code".to_string()),
                ]),
                vec![Short, Marathon],
            ),
        ];
        for (article, expected) in cases {
            assert_eq!(categories(&article), expected, "{:?}", article.blocks.len());
        }
    }

    #[test]
    fn long_threshold() {
        let blocks = vec![
            para(1_000),
            section("A"),
            para(4_000),
            subsection("A.1"),
            para(4_998),
            section("B"),
            para(1),
            section("C"),
            para(10),
            section("D"),
            para(10),
        ];
        let article = article(blocks.clone());
        let long = article.passage(Category::Long).unwrap();
        let through_b = build(&blocks[..7], ParagraphIdx::from(0));
        assert_eq!(through_b.typable_len(), 10_002);
        assert_eq!(
            build(&blocks[..5], ParagraphIdx::from(0)).typable_len(),
            10_000
        );
        assert_eq!(long, through_b);
        assert!(matches!(
            long.tokens().last(),
            Some(Token::Type { ch: 'a', .. })
        ));
    }

    #[test]
    fn marathon_from() {
        let article = article(vec![
            para(3),
            section("A"),
            para(2),
            Block::Skip("x".to_string()),
            Block::Paragraph(vec![
                Span::Shown("ω".to_string()),
                Span::Text("bc".to_string()),
            ]),
            subsection("A.1"),
            para(4),
        ]);
        assert_eq!(article.paragraph_count(), 4);
        let full = article.passage(Category::Marathon).unwrap();
        assert_eq!(full.paragraph_starts(), &[0, 5, 9, 14]);
        let from = article.marathon_from(ParagraphIdx::from(2)).unwrap();
        assert_eq!(from.first_paragraph(), ParagraphIdx::from(2));
        assert_eq!(from.tokens(), &full.tokens()[9..]);
        assert_eq!(from.paragraph_starts(), &[0, 5]);
        let last = article.marathon_from(ParagraphIdx::from(3)).unwrap();
        assert_eq!(last.paragraph_starts(), &[0]);
        assert_eq!(last.typable_len(), 4);
        assert_eq!(article.marathon_from(ParagraphIdx::from(4)), None);
    }

    #[test]
    fn breaks_and_headings() {
        let article = article(vec![
            Block::Paragraph(vec![
                Span::Text("ab".to_string()),
                Span::Math("x".to_string()),
            ]),
            section("S"),
            subsection("T"),
            Block::Skip("code".to_string()),
            Block::Paragraph(vec![
                Span::Shown("ω".to_string()),
                Span::Text("c".to_string()),
            ]),
            section("U"),
        ]);
        let passage = article.passage(Category::Marathon).unwrap();
        let typed = |ch, style| Token::Type { ch, style };
        let show = |text: &str, style| Token::Show {
            text: text.to_string(),
            style,
        };
        assert_eq!(
            passage.tokens(),
            &[
                typed('a', Style::Text),
                typed('b', Style::Text),
                typed('x', Style::Math),
                typed('\n', Style::Break),
                show("S", Style::Section),
                show("T", Style::Subsection),
                show("code", Style::Skipped),
                show("ω", Style::Shown),
                typed('c', Style::Text),
                show("U", Style::Section),
            ]
        );
        assert_eq!(passage.paragraph_starts(), &[0, 7]);
        assert_eq!(passage.typable_len(), 5);
    }

    #[test]
    fn shown_style() {
        let show = |text: &str, style| Token::Show {
            text: text.to_string(),
            style,
        };
        let inline_last = article(vec![
            Block::Skip("code".to_string()),
            Block::Paragraph(vec![
                Span::Shown("α".to_string()),
                Span::Text("a".to_string()),
                Span::Shown("β".to_string()),
            ]),
        ]);
        let passage = inline_last.passage(Category::Marathon).unwrap();
        assert_eq!(
            passage.tokens(),
            &[
                show("code", Style::Skipped),
                show("α", Style::Shown),
                Token::Type {
                    ch: 'a',
                    style: Style::Text
                },
                show("β", Style::Shown),
            ]
        );
        let skip_last = article(vec![para(1), Block::Skip("code".to_string())]);
        let passage = skip_last.passage(Category::Marathon).unwrap();
        assert_eq!(passage.tokens().last(), Some(&show("code", Style::Skipped)));
        let json =
            serde_json::to_string(&inline_last.passage(Category::Marathon).unwrap()).unwrap();
        assert!(
            json.ends_with(
                r#"{"style":"shown","show":"β"}],"paragraph_starts":[1],"first_paragraph":0}"#
            ),
            "{json}"
        );
    }

    fn spelled(passage: &Passage) -> String {
        let mut out = String::new();
        for token in passage.tokens() {
            match token {
                Token::Type { ch, .. } => out.push(*ch),
                Token::Show { text, style } => {
                    assert_eq!(*style, Style::Shown, "{text}");
                    out.push('{');
                    out.push_str(text);
                    out.push('}');
                }
            }
        }
        out
    }

    #[test]
    fn bracket_groups_with_a_shown_span_merge() {
        let rows: [(&str, &str); 14] = [
            ("Shqiperi [{ʃ}cip{əˈɾ}i] ist", "Shqiperi {[ʃcipəˈɾi]} ist"),
            (
                "Redox (/{ˈ}r{ɛ}d{ɒ}ks/ RED-oks) is",
                "Redox ({/ˈrɛdɒks/} RED-oks) is",
            ),
            ("[{ʃ}] und /{ʃ}/", "{[ʃ]} und {/ʃ/}"),
            ("Krieg [25] und [a, b]", "Krieg [25] und [a, b]"),
            ("a/b und c/d", "a/b und c/d"),
            ("a/b {x} c/d", "a/b {x} c/d"),
            ("{x} [a] /b/", "{x} [a] /b/"),
            ("[[{x}] y] z", "{[[x] y]} z"),
            ("[a /{x}/ b]", "{[a /x/ b]}"),
            ("[{x}", "[{x}"),
            ("{x}]", "{x}]"),
            ("[$a$ {b}]", "{[a b]}"),
            ("[{a}] [b] [{c} d]", "{[a]} [b] {[c d]}"),
            ("(/{a}/)", "({/a/})"),
        ];
        for (line, want) in rows {
            let src = alloc::format!(
                "title: T\nqid: Q1\nlang: en\ntopic: physics\nrevision: 1\nurl: https://example.org\nlicense: CC0 1.0\n\n{line}\n"
            );
            let article = crate::parse(&src).unwrap();
            let passage = article.passage(Category::Marathon).unwrap();
            assert_eq!(spelled(&passage), want, "{line}");
            let typable = want.chars().count()
                - passage
                    .tokens()
                    .iter()
                    .map(|token| match token {
                        Token::Show { text, .. } => text.chars().count() + 2,
                        Token::Type { .. } => 0,
                    })
                    .sum::<usize>();
            assert_eq!(passage.typable_len(), typable, "{line}");
        }
    }

    fn wire_sample() -> Passage {
        let article = article(vec![
            Block::Paragraph(vec![
                Span::Text("ab".to_string()),
                Span::Math("x".to_string()),
                Span::Shown("θ".to_string()),
                Span::Shown("".to_string()),
            ]),
            section("S"),
            Block::Paragraph(vec![Span::Text("c d".to_string())]),
        ]);
        article.marathon_from(ParagraphIdx::from(0)).unwrap()
    }

    #[test]
    fn wire_form_is_runs() {
        let json = serde_json::to_string(&wire_sample()).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"runs":[{"style":"text","type":"ab"},{"style":"math","type":"x"},"#,
                r#"{"style":"shown","show":"θ"},{"style":"shown","show":""},"#,
                r#"{"style":"break","type":"\n"},{"style":"section","show":"S"},"#,
                r#"{"style":"text","type":"c d"}],"paragraph_starts":[0,7],"first_paragraph":0}"#
            )
        );
    }

    #[test]
    fn wire_round_trip() {
        let long = article(vec![
            para(300),
            para(20),
            section("A"),
            para(10_000),
            subsection("B"),
            Block::Skip("code\nmore".to_string()),
            para(5),
        ]);
        let mut passages: Vec<Passage> = Category::ALL
            .into_iter()
            .filter_map(|category| long.passage(category))
            .collect();
        passages.push(wire_sample());
        passages.push(article(vec![]).passage(Category::Marathon).unwrap());
        for passage in passages {
            let json = serde_json::to_string(&passage).unwrap();
            assert_eq!(serde_json::from_str::<Passage>(&json).unwrap(), passage);
        }
    }

    #[test]
    fn wire_rejects() {
        let wire = |runs: &str, starts: &str| {
            alloc::format!(
                r#"{{"runs":[{runs}],"paragraph_starts":[{starts}],"first_paragraph":0}}"#
            )
        };
        let ab = r#"{"style":"text","type":"ab"}"#;
        for (bad, message) in [
            (
                wire(&alloc::format!(r#"{ab},{{"style":"text"}}"#), "0"),
                "run 1 has neither `type` nor `show`",
            ),
            (
                wire(r#"{"style":"text","type":"a","show":"b"}"#, "0"),
                "run 0 has both `type` and `show`",
            ),
            (
                wire(
                    &alloc::format!(r#"{ab},{ab},{{"style":"text","type":""}}"#),
                    "0",
                ),
                "run 2 has an empty `type`",
            ),
            (wire(ab, "0,2,1"), "paragraph start 1 after 2"),
            (wire(ab, "0,3"), "paragraph start 3 past 2 tokens"),
            (
                wire(r#"{"style":"Text","type":"ab"}"#, "0"),
                "unknown variant `Text`",
            ),
        ] {
            let error = serde_json::from_str::<Passage>(&bad).unwrap_err();
            assert!(error.to_string().contains(message), "{bad}: {error}");
        }
    }
}
