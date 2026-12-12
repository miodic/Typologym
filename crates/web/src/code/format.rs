//! The numbers and values of the code section as text: solve times, instruction counts, and Python values the way Python prints them.

use alloc::string::String;
use core::fmt::Write;

use coding::Value;
use corpus::Lang;

/// A solve time with tenths: `0:42,1` or `1:02:03,4` in German, with a point in English.
pub(crate) fn solve_time(ms: u64, lang: Lang) -> String {
    let tenths = ms / 100;
    let (secs, tenth) = (tenths / 10, tenths % 10);
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let sep = match lang {
        Lang::De => ',',
        Lang::En => '.',
    };
    let mut out = String::new();
    if h > 0 {
        _ = write!(out, "{h}:{m:02}:{s:02}{sep}{tenth}");
    } else {
        _ = write!(out, "{m}:{s:02}{sep}{tenth}");
    }
    out
}

/// A count with the thousands separator of the language: `12.345` or `12,345`.
pub(crate) fn count(n: u64, lang: Lang) -> String {
    let sep = match lang {
        Lang::De => '.',
        Lang::En => ',',
    };
    let digits = alloc::format!("{n}");
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// `function(arg, ...)` with each argument as Python prints it.
pub(crate) fn call(function: &str, args: &[Value]) -> String {
    let mut out = String::from(function);
    out.push('(');
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        repr(arg, &mut out);
    }
    out.push(')');
    out
}

/// Appends `value` the way Python's `repr` prints it.
pub(crate) fn repr(value: &Value, out: &mut String) {
    match value {
        Value::None => out.push_str("None"),
        Value::Bool(true) => out.push_str("True"),
        Value::Bool(false) => out.push_str("False"),
        Value::Int(n) => _ = write!(out, "{n}"),
        Value::Float(x) => float_repr(*x, out),
        Value::Str(s) => str_repr(s, out),
        Value::List(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                repr(item, out);
            }
            out.push(']');
        }
    }
}

fn float_repr(x: f64, out: &mut String) {
    if x.is_nan() {
        out.push_str("nan");
        return;
    }
    // Why: `{:?}` matches the digits and exponent thresholds of Python's `repr` and differs only in the exponent's sign and width.
    let debug = alloc::format!("{x:?}");
    match debug.split_once('e') {
        None => out.push_str(&debug),
        Some((mantissa, exponent)) => {
            let (sign, digits) = match exponent.strip_prefix('-') {
                Some(digits) => ('-', digits),
                None => ('+', exponent),
            };
            _ = write!(out, "{mantissa}e{sign}{digits:0>2}");
        }
    }
}

fn str_repr(s: &str, out: &mut String) {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c == '\u{7f}' => _ = write!(out, "\\x{:02x}", c as u32),
            c => out.push(c),
        }
    }
    out.push(quote);
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn solve_times() {
        assert_eq!(solve_time(0, Lang::De), "0:00,0");
        assert_eq!(solve_time(42_199, Lang::De), "0:42,1");
        assert_eq!(solve_time(83_450, Lang::En), "1:23.4");
        assert_eq!(solve_time(3_723_400, Lang::De), "1:02:03,4");
    }

    #[test]
    fn counts() {
        assert_eq!(count(0, Lang::De), "0");
        assert_eq!(count(999, Lang::En), "999");
        assert_eq!(count(1_000, Lang::De), "1.000");
        assert_eq!(count(12_345_678_901, Lang::En), "12,345,678,901");
    }

    #[test]
    fn python_repr() {
        let s = |v: &str| Value::Str(v.into());
        let rows = [
            (Value::None, "None"),
            (Value::Bool(true), "True"),
            (Value::Int(-7), "-7"),
            (Value::Float(3.0), "3.0"),
            (Value::Float(-0.0), "-0.0"),
            (Value::Float(0.1), "0.1"),
            (Value::Float(19.634_954_084_936_208), "19.634954084936208"),
            (Value::Float(1e-9), "1e-09"),
            (Value::Float(0.0001), "0.0001"),
            (Value::Float(0.000_01), "1e-05"),
            (Value::Float(1e16), "1e+16"),
            (Value::Float(1.5e300), "1.5e+300"),
            (Value::Float(f64::INFINITY), "inf"),
            (Value::Float(f64::NAN), "nan"),
            (s("Straße"), "'Straße'"),
            (s("it's"), "\"it's\""),
            (s("'\""), "'\\'\"'"),
            (s("a\\b\nc\u{1}"), "'a\\\\b\\nc\\x01'"),
            (
                Value::List(vec![
                    Value::Int(1),
                    s("ä"),
                    Value::List(vec![]),
                    Value::None,
                ]),
                "[1, 'ä', [], None]",
            ),
        ];
        for (value, want) in rows {
            let mut out = String::new();
            repr(&value, &mut out);
            assert_eq!(out, want, "{value:?}");
        }
        assert_eq!(
            call(
                "merge",
                &[Value::List(vec![Value::Int(1)]), Value::List(vec![])]
            ),
            "merge([1], [])"
        );
    }
}
