use alloc::string::String;
use alloc::vec::Vec;

use crate::{Lang, Span};

pub fn adapt(lang: Lang, raw: &str) -> Vec<Span> {
    let raw = strip_footnotes(raw);
    let mut mapped = String::with_capacity(raw.len());
    let mut prev = None;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        let next = chars.peek().copied();
        map_char(lang, ch, prev, next, &mut mapped);
        prev = Some(ch);
    }

    let mut spans = Vec::new();
    let mut run = String::new();
    let mut run_is_text = true;
    let mut push = |ch: char| {
        let is_text = lang.is_typable(ch);
        if is_text != run_is_text && !run.is_empty() {
            let done = core::mem::take(&mut run);
            spans.push(if run_is_text {
                Span::Text(done)
            } else {
                Span::Shown(done)
            });
        }
        run_is_text = is_text;
        run.push(ch);
    };
    for (idx, word) in mapped.split_whitespace().enumerate() {
        if idx > 0 {
            push(' ');
        }
        word.chars().for_each(&mut push);
    }
    if !run.is_empty() {
        spans.push(if run_is_text {
            Span::Text(run)
        } else {
            Span::Shown(run)
        });
    }
    spans
}

pub fn normalize_latex(src: &str) -> String {
    let src = src.trim();
    let inner = unwrap_displaystyle(src).unwrap_or(src);
    let mut out = String::with_capacity(inner.len() + 1);
    for (idx, word) in inner.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.ends_with('\\') {
        out.push(' ');
    }
    out
}

fn unwrap_displaystyle(src: &str) -> Option<&str> {
    let rest = src.strip_prefix("{\\displaystyle")?;
    if rest.chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let inner = rest.strip_suffix('}')?;
    let mut depth = 0_usize;
    let mut escaped = false;
    for ch in inner.chars() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth == 0).then_some(inner)
}

fn map_char(lang: Lang, ch: char, prev: Option<char>, next: Option<char>, out: &mut String) {
    if lang.is_typable(ch) {
        out.push(ch);
        return;
    }
    let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let mapped = match ch {
        '\u{2013}' | '\u{2014}' | '\u{2015}' if is_digit(prev) && is_digit(next) => "-",
        '\u{2013}' | '\u{2014}' | '\u{2015}' => " - ",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2212}' => "-",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{00AB}' | '\u{00BB}'
        | '\u{2033}' => "\"",
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2039}' | '\u{203A}'
        | '\u{2032}' => "'",
        '\u{2026}' => "...",
        '\u{00D7}' => "x",
        '\u{00AD}'
        | '\u{200B}'
        | '\u{200C}'
        | '\u{200D}'
        | '\u{200E}'
        | '\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}'
        | '\u{FEFF}' => "",
        '\u{0300}'..='\u{036F}' => "",
        _ if ch.is_whitespace() => " ",
        _ => match base_letter(ch) {
            Some(base) => base,
            None => {
                out.push(ch);
                return;
            }
        },
    };
    out.push_str(mapped);
}
const fn base_letter(ch: char) -> Option<&'static str> {
    Some(match ch {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => "A",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'Æ' => "AE",
        'æ' => "ae",
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'Ð' | 'Ď' | 'Đ' => "D",
        'ð' | 'ď' | 'đ' => "d",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => "E",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => "G",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'Ĥ' | 'Ħ' => "H",
        'ĥ' | 'ħ' => "h",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => "I",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'Ĳ' => "IJ",
        'ĳ' => "ij",
        'Ĵ' => "J",
        'ĵ' => "j",
        'Ķ' => "K",
        'ķ' | 'ĸ' => "k",
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ŀ' | 'Ł' => "L",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'Ñ' | 'Ń' | 'Ņ' | 'Ň' | 'Ŋ' => "N",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŋ' => "n",
        'ŉ' => "'n",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => "O",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'Œ' => "OE",
        'œ' => "oe",
        'Ŕ' | 'Ŗ' | 'Ř' => "R",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'Ś' | 'Ŝ' | 'Ş' | 'Š' => "S",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' => "s",
        'ß' => "ss",
        'Ţ' | 'Ť' | 'Ŧ' => "T",
        'ţ' | 'ť' | 'ŧ' => "t",
        'Þ' => "Th",
        'þ' => "th",
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => "U",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'Ŵ' => "W",
        'ŵ' => "w",
        'Ý' | 'Ŷ' | 'Ÿ' => "Y",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'Ź' | 'Ż' | 'Ž' => "Z",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}
fn strip_footnotes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('[') {
        let (before, from_open) = rest.split_at(open);
        out.push_str(before);
        let after_word = out.chars().next_back().is_some_and(char::is_alphanumeric);
        match footnote_len(from_open).filter(|_| !after_word) {
            Some(len) => rest = &from_open[len..],
            None => {
                out.push('[');
                rest = &from_open[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
fn footnote_len(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let close = bytes.iter().position(|&b| b == b']')?;
    let inner = bytes.get(1..close)?;
    let digits_from = inner
        .iter()
        .rposition(|b| !b.is_ascii_digit())
        .map_or(0, |idx| idx + 1);
    let (label, digits) = inner.split_at(digits_from);
    let label_ok = match label {
        [] => true,
        [word @ .., b' '] => {
            let word = word.strip_suffix(b".").unwrap_or(word);
            !word.is_empty() && word.iter().all(u8::is_ascii_alphabetic)
        }
        _ => false,
    };
    (!digits.is_empty() && label_ok).then_some(close + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;

    fn text(s: &str) -> Span {
        Span::Text(s.to_string())
    }

    fn shown(s: &str) -> Span {
        Span::Shown(s.to_string())
    }

    #[test]
    fn table() {
        let cases: Vec<(Lang, &str, Vec<Span>)> = vec![
            (Lang::En, "plain text", vec![text("plain text")]),
            (Lang::En, "a \u{2014} b", vec![text("a - b")]),
            (Lang::En, "a\u{2014}b", vec![text("a - b")]),
            (Lang::En, "word\u{2013}word", vec![text("word - word")]),
            (Lang::En, "1990\u{2013}2000", vec![text("1990-2000")]),
            (Lang::En, "pp. 12\u{2014}15", vec![text("pp. 12-15")]),
            (Lang::En, "1990 \u{2013} 2000", vec![text("1990 - 2000")]),
            (Lang::En, "well\u{2010}known", vec![text("well-known")]),
            (Lang::En, "\u{201C}quoted\u{201D}", vec![text("\"quoted\"")]),
            (
                Lang::De,
                "\u{201E}zitiert\u{201C}",
                vec![text("\"zitiert\"")],
            ),
            (Lang::De, "\u{201A}halb\u{2018}", vec![text("'halb'")]),
            (Lang::En, "it\u{2019}s", vec![text("it's")]),
            (Lang::En, "wait\u{2026}", vec![text("wait...")]),
            (Lang::En, "\u{2212}5 \u{00D7} 3", vec![text("-5 x 3")]),
            (
                Lang::En,
                "a\u{00A0}b\u{2009}c\u{202F}d",
                vec![text("a b c d")],
            ),
            (Lang::En, "  a \n\t b\r\n\n c  ", vec![text("a b c")]),
            (Lang::En, "\n", vec![]),
            (Lang::En, "", vec![]),
            (
                Lang::En,
                "fact.[1] More [12] text [note 3]. Then,[4] end",
                vec![text("fact. More text . Then, end")],
            ),
            (
                Lang::De,
                "Satz.[Anm. 2] und mehr",
                vec![text("Satz. und mehr")],
            ),
            (
                Lang::En,
                "[citation] [1a] [x y 1]",
                vec![text("[citation] [1a] [x y 1]")],
            ),
            (Lang::En, "array[i] and [a]", vec![text("array[i] and [a]")]),
            (
                Lang::En,
                "array[25] and x\u{00E9}[3]",
                vec![text("array[25] and xe[3]")],
            ),
            (
                Lang::En,
                "Erd\u{0151}s caf\u{00E9} na\u{00EF}ve",
                vec![text("Erdos cafe naive")],
            ),
            (
                Lang::En,
                "Schr\u{00F6}dinger Stra\u{00DF}e",
                vec![text("Schrodinger Strasse")],
            ),
            (
                Lang::De,
                "Schr\u{00F6}dinger Stra\u{00DF}e \u{00C4}",
                vec![text("Schrödinger Straße Ä")],
            ),
            (
                Lang::De,
                "Poincar\u{00E9} \u{0141}\u{00F3}d\u{017A}",
                vec![text("Poincare Lodz")],
            ),
            (Lang::En, "\u{0153}uvre \u{00C6}", vec![text("oeuvre AE")]),
            (Lang::En, "e\u{0301}", vec![text("e")]),
            (Lang::En, "ph\u{014D}\u{0302}s", vec![text("phos")]),
            (Lang::De, "pho\u{0308}s", vec![text("phos")]),
            (
                Lang::En,
                "soft\u{00AD}hyphen zero\u{200B}width \u{2060}x\u{2060} \u{2061}\u{2062}\u{2063}\u{2064}\u{FEFF}y\u{200C}\u{200D}",
                vec![text("softhyphen zerowidth x y")],
            ),
            (
                Lang::En,
                "left\u{200E}to\u{200F}right \u{202A}a\u{202B}b\u{202C}c\u{202D}d\u{202E}e",
                vec![text("lefttoright abcde")],
            ),
            (
                Lang::De,
                "iso\u{2066}la\u{2067}te\u{2068}d\u{2069} \u{2066}1\u{2069}",
                vec![text("isolated 1")],
            ),
            (
                Lang::En,
                "the letter \u{03C9} and \u{03B1}\u{03B2} end",
                vec![
                    text("the letter "),
                    shown("\u{03C9}"),
                    text(" and "),
                    shown("\u{03B1}\u{03B2}"),
                    text(" end"),
                ],
            ),
            (Lang::En, "\u{2192}", vec![shown("\u{2192}")]),
            (
                Lang::En,
                "\u{6F22}\u{5B57} kanji",
                vec![shown("\u{6F22}\u{5B57}"), text(" kanji")],
            ),
            (
                Lang::En,
                "photosynthesis (from Greek) is kept",
                vec![text("photosynthesis (from Greek) is kept")],
            ),
            (Lang::En, "$5 {x} \\ #", vec![text("$5 {x} \\ #")]),
        ];
        for (lang, raw, expected) in cases {
            assert_eq!(adapt(lang, raw), expected, "{lang} {raw:?}");
        }
    }

    #[test]
    fn output_is_typable() {
        let raw: String = (0_u32..0x3000).filter_map(char::from_u32).collect();
        let raw = alloc::format!("{raw} 1990\u{2013}2000 [1] tail");
        for lang in Lang::ALL {
            let spans = adapt(lang, &raw);
            assert!(!spans.is_empty());
            for span in &spans {
                match span {
                    Span::Text(s) => {
                        assert!(s.chars().all(|ch| lang.is_typable(ch)), "{lang} {s:?}");
                    }
                    Span::Shown(s) => assert!(!s.chars().any(|ch| lang.is_typable(ch))),
                    Span::Math(_) => panic!("adapt returned math"),
                }
            }
        }
    }

    #[test]
    fn latex() {
        let cases = [
            ("{\\displaystyle x^{2}+y^{2}}", "x^{2}+y^{2}"),
            ("  {\\displaystyle   a \n\t b }  ", "a b"),
            ("{\\displaystyle {a}}", "{a}"),
            ("{\\displaystyle a}{b}", "{\\displaystyle a}{b}"),
            ("{\\displaystylex}", "{\\displaystylex}"),
            ("{\\displaystyle \\}}", "\\}"),
            ("a   b", "a b"),
            ("{\\displaystyle a\\\\}", "a\\\\ "),
            ("x \\", "x \\ "),
            ("a\\ ", "a\\ "),
            ("", ""),
        ];
        for (src, expected) in cases {
            assert_eq!(normalize_latex(src), expected, "{src:?}");
        }
    }
}
