use core::mem;

use corpus::{Block, HeadingLevel, Lang, Span, adapt, normalize_latex};
use ego_tree::NodeRef;
use scraper::{ElementRef, Html, Node};

const TRAILING_EN: [&str; 11] = [
    "References",
    "See also",
    "Further reading",
    "External links",
    "Notes",
    "Bibliography",
    "Sources",
    "Citations",
    "Footnotes",
    "Notes and references",
    "Explanatory notes",
];

const TRAILING_DE: [&str; 8] = [
    "Einzelnachweise",
    "Literatur",
    "Weblinks",
    "Siehe auch",
    "Anmerkungen",
    "Quellen",
    "Belege",
    "Fußnoten",
];

const BLOCK_DROP_NAMES: [&str; 18] = [
    "table",
    "figure",
    "ul",
    "ol",
    "style",
    "link",
    "meta",
    "script",
    "figcaption",
    "blockquote",
    "cite",
    "center",
    "gallery",
    "span",
    "img",
    "a",
    "audio",
    "video",
];

const BLOCK_DROP_CLASSES: [&str; 38] = [
    "hatnote",
    "navbox",
    "navbox-styles",
    "infobox",
    "reflist",
    "mw-references-wrap",
    "thumb",
    "noprint",
    "metadata",
    "ambox",
    "sidebar",
    "shortdescription",
    "portalbox",
    "side-box",
    "mw-empty-elt",
    "dablink",
    "toc",
    "gallery",
    "sistersitebox",
    "mw-references-columns",
    "refbegin",
    "box-Multiple_issues",
    "rellink",
    "sieheauch",
    "hauptartikel",
    "navigation-not-searchable",
    "BoxenVerschmelzen",
    "NavFrame",
    "mw-collapsible",
    "cite",
    "quotebox",
    "templatequotecite",
    "floatright",
    "floatleft",
    "float-right",
    "float-left",
    "excerpt-hat",
    "poem",
];

const INLINE_DROP_NAMES: [&str; 9] = [
    "style", "link", "meta", "script", "img", "audio", "video", "figure", "br",
];

const INLINE_DROP_CLASSES: [&str; 9] = [
    "noprint",
    "Inline-Template",
    "mw-ref",
    "reference",
    "metadata",
    "geo-nondefault",
    "sortkey",
    "mw-empty-elt",
    "Abbr-Text",
];

// Why: 40 letters trades kept prose `dd` text against kept formula labels and a rerun of `corpus-fetch --force` with a read of its `dd` paragraphs measures it again.
const DD_PROSE_LETTERS: usize = 40;

#[must_use]
pub(crate) fn extract(lang: Lang, html: &str) -> Vec<Block> {
    let doc = Html::parse_document(html);
    let root = doc.root_element();
    let body = root
        .child_elements()
        .find(|el| el.value().name() == "body")
        .unwrap_or(root);
    let mut walker = Walker {
        lang,
        blocks: Vec::new(),
        stop: false,
    };
    walker.walk(*body);
    drop_empty_headings(walker.blocks)
}

enum Piece {
    Text(String),
    Math(String),
}

enum Part {
    Prose(Vec<Piece>),
    Display(String),
}

#[derive(Default)]
struct Flat {
    parts: Vec<Part>,
    pieces: Vec<Piece>,
    text: String,
}

impl Flat {
    fn flush_text(&mut self) {
        if !self.text.is_empty() {
            self.pieces.push(Piece::Text(mem::take(&mut self.text)));
        }
    }

    fn cut(&mut self) {
        self.flush_text();
        if !self.pieces.is_empty() {
            self.parts.push(Part::Prose(mem::take(&mut self.pieces)));
        }
    }
}

struct Walker {
    lang: Lang,
    blocks: Vec<Block>,
    stop: bool,
}

impl Walker {
    fn walk(&mut self, node: NodeRef<'_, Node>) {
        for child in node.children() {
            if self.stop {
                return;
            }
            if let Some(el) = ElementRef::wrap(child) {
                self.element(el);
            }
        }
    }

    fn element(&mut self, el: ElementRef<'_>) {
        let name = el.value().name();
        match name {
            "section" => self.walk(*el),
            "h2" | "h3" => {
                let text = heading_text(self.lang, el);
                if name == "h2" && is_trailing(self.lang, &text) {
                    self.stop = true;
                    return;
                }
                let level = if name == "h2" {
                    HeadingLevel::Section
                } else {
                    HeadingLevel::Subsection
                };
                self.blocks.push(Block::Heading { level, text });
            }
            "h4" | "h5" | "h6" => {}
            "p" if is_pseudo_heading(el) => {}
            "p" => {
                let parts = flatten(el);
                self.push_parts(parts);
            }
            "pre" => self.push_skip(code_text(el)),
            "dl" => self.dl(el),
            _ if is_math(el) => {
                if let Some(src) = math_src(el) {
                    self.push_skip(normalize_latex(&src));
                }
            }
            _ if has_class(el, "mw-highlight")
                || typeof_has(el, "mw:Extension/syntaxhighlight") =>
            {
                self.push_skip(code_text(el));
            }
            _ if is_block_dropped(el) => {}
            _ => self.walk(*el),
        }
    }

    fn push_skip(&mut self, text: String) {
        if !text.is_empty() {
            self.blocks.push(Block::Skip(text));
        }
    }

    fn push_parts(&mut self, parts: Vec<Part>) {
        for part in parts {
            match part {
                Part::Prose(pieces) => {
                    if let Some(block) = paragraph(self.lang, pieces) {
                        self.blocks.push(block);
                    }
                }
                Part::Display(src) => self.push_skip(normalize_latex(&src)),
            }
        }
    }

    fn dl(&mut self, el: ElementRef<'_>) {
        if let Some(sources) = dl_math(el) {
            let latex: Vec<String> = sources.iter().map(|src| normalize_latex(src)).collect();
            self.push_skip(latex.join("\n"));
            return;
        }
        if el
            .child_elements()
            .any(|child| child.value().name() == "dt")
        {
            return;
        }
        for dd in el
            .child_elements()
            .filter(|child| child.value().name() == "dd")
        {
            let parts = flatten(dd);
            let mut maths = Vec::new();
            let mut letters = 0;
            for part in &parts {
                match part {
                    Part::Display(src) => maths.push(normalize_latex(src)),
                    Part::Prose(pieces) => {
                        for piece in pieces {
                            match piece {
                                Piece::Math(src) => maths.push(normalize_latex(src)),
                                Piece::Text(text) => {
                                    letters += text.chars().filter(|ch| ch.is_alphabetic()).count();
                                }
                            }
                        }
                    }
                }
            }
            if letters >= DD_PROSE_LETTERS && ends_sentence(&parts) {
                self.push_parts(parts);
            } else if !maths.is_empty() {
                self.push_skip(maths.join("\n"));
            }
            for nested in dd
                .child_elements()
                .filter(|child| child.value().name() == "dl")
            {
                self.dl(nested);
            }
        }
    }
}

fn is_trailing(lang: Lang, title: &str) -> bool {
    let names: &[&str] = match lang {
        Lang::En => &TRAILING_EN,
        Lang::De => &TRAILING_DE,
    };
    let title = title.trim();
    names.iter().any(|name| name.eq_ignore_ascii_case(title))
}

fn has_class(el: ElementRef<'_>, class: &str) -> bool {
    el.value().classes().any(|c| c == class)
}

fn typeof_has(el: ElementRef<'_>, ty: &str) -> bool {
    el.value()
        .attr("typeof")
        .is_some_and(|value| value.split_whitespace().any(|t| t == ty))
}

fn is_math(el: ElementRef<'_>) -> bool {
    typeof_has(el, "mw:Extension/math")
}

fn is_hidden(el: ElementRef<'_>) -> bool {
    el.value()
        .attr("style")
        .is_some_and(|style| style.replace(' ', "").contains("display:none"))
}

fn math_src(el: ElementRef<'_>) -> Option<String> {
    let data = el.value().attr("data-mw")?;
    let value: serde_json::Value = serde_json::from_str(data).ok()?;
    value
        .get("body")?
        .get("extsrc")?
        .as_str()
        .map(str::to_string)
}

fn is_block_dropped(el: ElementRef<'_>) -> bool {
    BLOCK_DROP_NAMES.contains(&el.value().name())
        || is_hidden(el)
        || BLOCK_DROP_CLASSES.iter().any(|class| has_class(el, class))
        || el
            .value()
            .attr("role")
            .is_some_and(|role| matches!(role, "note" | "navigation" | "presentation"))
}

fn is_inline_dropped(el: ElementRef<'_>) -> bool {
    let name = el.value().name();
    INLINE_DROP_NAMES.contains(&name)
        || typeof_has(el, "mw:Extension/ref")
        || typeof_has(el, "mw:Extension/phonos")
        || is_hidden(el)
        || INLINE_DROP_CLASSES.iter().any(|class| has_class(el, class))
        || (name == "sup" && is_bracketed(el))
}

fn is_bracketed(el: ElementRef<'_>) -> bool {
    let text: String = el.text().collect();
    let text = text.trim();
    text.starts_with('[') && text.ends_with(']')
}

fn flatten(el: ElementRef<'_>) -> Vec<Part> {
    let mut flat = Flat::default();
    flatten_into(*el, &mut flat);
    flat.cut();
    flat.parts
}

fn flatten_into(node: NodeRef<'_, Node>, flat: &mut Flat) {
    for child in node.children() {
        if let Node::Text(text) = child.value() {
            flat.text.push_str(text);
            continue;
        }
        let Some(el) = ElementRef::wrap(child) else {
            continue;
        };
        if is_math(el) {
            let Some(src) = math_src(el) else {
                continue;
            };
            if has_class(el, "mwe-math-element-block") {
                flat.cut();
                flat.parts.push(Part::Display(src));
            } else {
                flat.flush_text();
                flat.pieces.push(Piece::Math(src));
            }
        } else if el.value().name() != "dl" && !is_inline_dropped(el) {
            if el.value().name() == "sup" && el.text().any(|text| !text.trim().is_empty()) {
                flat.text.push('^');
            }
            flatten_into(child, flat);
        }
    }
}

const fn is_format_char(ch: char) -> bool {
    matches!(ch, '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}

fn collapse(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut space = false;
    for ch in raw.chars().filter(|&ch| !is_format_char(ch)) {
        if ch.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(ch);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

fn tidy(text: &str) -> String {
    text.replace("( )", "()")
        .replace(" ()", "")
        .replace("()", "")
        .replace("(; ", "(")
        .replace("(, ", "(")
        .replace(" ,", ",")
}

fn push_span(spans: &mut Vec<Span>, span: Span) {
    match (spans.last_mut(), span) {
        (Some(Span::Text(last)), Span::Text(next))
        | (Some(Span::Shown(last)), Span::Shown(next)) => {
            last.push_str(&next);
        }
        (Some(Span::Math(last)), Span::Math(next)) => {
            last.push(' ');
            last.push_str(&next);
        }
        (_, span) => spans.push(span),
    }
}

fn spans(lang: Lang, pieces: Vec<Piece>) -> Vec<Span> {
    let mut spans = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Text(raw) => {
                let text = tidy(&collapse(&raw));
                if text.starts_with(' ') {
                    push_span(&mut spans, Span::Text(" ".to_string()));
                }
                for span in adapt(lang, &text) {
                    push_span(&mut spans, span);
                }
                if text.len() > 1 && text.ends_with(' ') {
                    push_span(&mut spans, Span::Text(" ".to_string()));
                }
            }
            Piece::Math(src) => {
                let latex = normalize_latex(&src);
                if !latex.is_empty() {
                    push_span(&mut spans, Span::Math(latex));
                }
            }
        }
    }
    if let Some(Span::Text(first)) = spans.first_mut() {
        *first = first.trim_start().to_string();
    }
    if let Some(Span::Text(last)) = spans.last_mut() {
        *last = last.trim_end().to_string();
    }
    spans.retain(|span| match span {
        Span::Text(s) | Span::Math(s) | Span::Shown(s) => !s.is_empty(),
    });
    spans
}

fn paragraph(lang: Lang, pieces: Vec<Piece>) -> Option<Block> {
    let spans = spans(lang, pieces);
    let typable = spans.iter().any(|span| match span {
        Span::Text(text) => text.chars().any(char::is_alphanumeric),
        Span::Math(_) => true,
        Span::Shown(_) => false,
    });
    typable.then_some(Block::Paragraph(spans))
}

fn heading_text(lang: Lang, el: ElementRef<'_>) -> String {
    let mut text = String::new();
    for part in flatten(el) {
        let pieces = match part {
            Part::Prose(pieces) => pieces,
            Part::Display(src) => vec![Piece::Math(src)],
        };
        for span in spans(lang, pieces) {
            match span {
                Span::Text(s) | Span::Shown(s) => text.push_str(&s),
                Span::Math(latex) => text.push_str(&latex),
            }
        }
    }
    text.trim().to_string()
}

fn dl_math(el: ElementRef<'_>) -> Option<Vec<String>> {
    let mut sources = Vec::new();
    for child in el.children() {
        match child.value() {
            Node::Text(text) if text.trim().is_empty() => {}
            Node::Comment(_) => {}
            Node::Element(dd) if dd.name() == "dd" => {
                for inner in child.children() {
                    match inner.value() {
                        Node::Text(text) if text.trim().is_empty() => {}
                        Node::Element(_) => {
                            let math = ElementRef::wrap(inner).filter(|el| is_math(*el))?;
                            sources.push(math_src(math)?);
                        }
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
    }
    (!sources.is_empty()).then_some(sources)
}

fn ends_sentence(parts: &[Part]) -> bool {
    let Some(Part::Prose(pieces)) = parts.last() else {
        return false;
    };
    let last = pieces.iter().rev().find(|piece| match piece {
        Piece::Text(text) => !collapse(text).trim().is_empty(),
        Piece::Math(_) => true,
    });
    match last {
        Some(Piece::Text(text)) => collapse(text).trim_end().ends_with(['.', '!', '?', ':']),
        Some(Piece::Math(_)) | None => false,
    }
}

fn code_text(el: ElementRef<'_>) -> String {
    let mut raw = String::new();
    for node in el.descendants() {
        match node.value() {
            Node::Text(text) => raw.push_str(text),
            Node::Element(inner) if inner.name() == "br" => raw.push('\n'),
            _ => {}
        }
    }
    let lines: Vec<&str> = raw.lines().map(str::trim_end).collect();
    let indent = lines
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let body: Vec<&str> = lines
        .iter()
        .map(|line| line.get(indent..).unwrap_or(""))
        .collect();
    body.join("\n").trim_matches('\n').to_string()
}

fn is_pseudo_heading(el: ElementRef<'_>) -> bool {
    let mut bold = 0;
    for child in el.children() {
        match child.value() {
            Node::Text(text) if text.trim().is_empty() => {}
            Node::Element(inner) if inner.name() == "b" => bold += 1,
            Node::Element(inner) if matches!(inner.name(), "link" | "style" | "meta") => {}
            _ => return false,
        }
    }
    bold == 1
}

const fn rank(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::Section => 1,
        HeadingLevel::Subsection => 2,
    }
}

fn drop_empty_headings(blocks: Vec<Block>) -> Vec<Block> {
    let mut out = Vec::with_capacity(blocks.len());
    let mut next_heading: Option<u8> = None;
    let mut content_after = false;
    for block in blocks.into_iter().rev() {
        if let Block::Heading { level, .. } = &block {
            let level = rank(*level);
            if !content_after && next_heading.is_none_or(|next| next <= level) {
                continue;
            }
            next_heading = Some(level);
            content_after = false;
        } else {
            content_after = true;
            next_heading = None;
        }
        out.push(block);
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests;
