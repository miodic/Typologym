//! The numbers the screens show, formatted for one language, and the point mapping of the WPM chart.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::time::Duration;

use corpus::Lang;

/// The WPM a time estimate assumes for a player with no best yet.
pub(crate) const DEFAULT_WPM: f64 = 40.0;

/// The minutes that `chars` typable characters take at `wpm`, rounded up, at least 1.
pub(crate) fn minutes_estimate(chars: u32, wpm: f64) -> u32 {
    let wpm = if wpm.is_finite() && wpm >= 1.0 {
        wpm
    } else {
        DEFAULT_WPM
    };
    let minutes = (f64::from(chars) / 5.0 / wpm).ceil();
    (minutes as u32).max(1)
}

/// Accuracy in tenths of a percent, rounded down, so any error reads below 100 %.
pub(crate) fn accuracy_permille(typed: u32, errors: u32) -> u32 {
    let all = u64::from(typed) + u64::from(errors);
    if all == 0 {
        return 0;
    }
    u32::try_from(u64::from(typed) * 1000 / all).unwrap_or(1000)
}

/// Accuracy in tenths of a percent from a ratio, rounded down, and never 1000 for a ratio below 1.
pub(crate) fn ratio_permille(accuracy: f64) -> u32 {
    if !accuracy.is_finite() || accuracy <= 0.0 {
        return 0;
    }
    if accuracy >= 1.0 {
        return 1000;
    }
    let permille = (accuracy * 1000.0).floor() as u32;
    permille.min(999)
}

/// `97,3 %` in German and `97.3%` in English.
pub(crate) fn percent(permille: u32, lang: Lang) -> String {
    let (whole, tenth) = (permille / 10, permille % 10);
    match lang {
        Lang::De => alloc::format!("{whole},{tenth} %"),
        Lang::En => alloc::format!("{whole}.{tenth}%"),
    }
}

/// A whole number with the thousands separator of the language: `12.345` or `12,345`.
pub(crate) fn thousands(n: u32, lang: Lang) -> String {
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

/// WPM rounded to a whole number.
pub(crate) fn wpm(wpm: f64) -> String {
    if wpm.is_finite() && wpm > 0.0 {
        alloc::format!("{wpm:.0}")
    } else {
        String::from("0")
    }
}

/// `m:ss`, or `h:mm:ss` from one hour on.
pub(crate) fn clock(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let mut out = String::new();
    if h > 0 {
        _ = write!(out, "{h}:{m:02}:{s:02}");
    } else {
        _ = write!(out, "{m}:{s:02}");
    }
    out
}

/// A time estimate: `12 min` below two hours, `2,5 h` or `2.5 h` from there, with a no-break space before the unit.
pub(crate) fn duration_estimate(minutes: u32, lang: Lang) -> String {
    if minutes < 120 {
        return alloc::format!("{minutes}\u{a0}min");
    }
    let tenths = minutes.div_ceil(6);
    let (whole, tenth) = (tenths / 10, tenths % 10);
    let sep = match lang {
        Lang::De => ',',
        Lang::En => '.',
    };
    if tenth == 0 {
        alloc::format!("{whole}\u{a0}h")
    } else {
        alloc::format!("{whole}{sep}{tenth}\u{a0}h")
    }
}

/// The chart's drawing area, in SVG user units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) pad: f64,
    /// The left margin, which holds the axis labels.
    pub(crate) left: f64,
}

/// The top of the WPM axis: the next multiple of 20 above the largest value, at least 20.
pub(crate) fn axis_top(values: &[f64]) -> f64 {
    let max = values
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);
    ((max / 20.0).floor() + 1.0) * 20.0
}

/// Maps each value to an SVG point: evenly spaced from `left` to the right edge, 0 at the bottom, `axis_top` at the top.
/// One value sits in the middle.
pub(crate) fn chart_points(values: &[f64], frame: Frame) -> Vec<(f64, f64)> {
    let top = axis_top(values);
    let inner_w = frame.width - frame.left - frame.pad;
    let inner_h = frame.height - 2.0 * frame.pad;
    let step = match values.len() {
        0 | 1 => 0.0,
        n => inner_w / (n - 1) as f64,
    };
    values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = if values.len() == 1 {
                frame.left + inner_w / 2.0
            } else {
                frame.left + step * i as f64
            };
            let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
            (x, frame.pad + inner_h * (1.0 - v / top))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_estimate_table() {
        let cases = [
            (0, 40.0, 1),
            (200, 40.0, 1),
            (201, 40.0, 2),
            (12_000, 40.0, 60),
            (12_000, 60.0, 40),
            (1_000, 0.0, 5),
            (1_000, f64::NAN, 5),
            (u32::MAX, 1.0, 858_993_459),
        ];
        for (chars, wpm, minutes) in cases {
            assert_eq!(minutes_estimate(chars, wpm), minutes, "{chars} at {wpm}");
        }
    }

    #[test]
    fn accuracy_rounds_down() {
        assert_eq!(accuracy_permille(0, 0), 0);
        assert_eq!(accuracy_permille(10, 0), 1000);
        assert_eq!(
            accuracy_permille(9999, 1),
            999,
            "one error never reads 100 %"
        );
        assert_eq!(accuracy_permille(973, 27), 973);
        assert_eq!(ratio_permille(0.973), 973);
        assert_eq!(ratio_permille(0.999_999), 999);
        assert_eq!(ratio_permille(1.0), 1000);
        assert_eq!(ratio_permille(f64::NAN), 0);
        assert_eq!(percent(973, Lang::De), "97,3 %");
        assert_eq!(percent(1000, Lang::En), "100.0%");
    }

    #[test]
    fn ratio_agrees_with_the_counts() {
        for keystrokes in 1..=3_000_u32 {
            for errors in 0..=keystrokes.min(60) {
                let typed = keystrokes - errors;
                let ratio = f64::from(typed) / f64::from(keystrokes);
                assert_eq!(
                    ratio_permille(ratio),
                    accuracy_permille(typed, errors),
                    "{typed} typed {errors} errors"
                );
            }
        }
        for permille in 0..=1000_u32 {
            assert_eq!(ratio_permille(f64::from(permille) / 1000.0), permille);
        }
    }

    #[test]
    fn number_formats() {
        assert_eq!(thousands(0, Lang::De), "0");
        assert_eq!(thousands(999, Lang::De), "999");
        assert_eq!(thousands(1_000, Lang::De), "1.000");
        assert_eq!(thousands(1_234_567, Lang::En), "1,234,567");
        assert_eq!(clock(Duration::from_millis(59_999)), "0:59");
        assert_eq!(clock(Duration::from_secs(3_723)), "1:02:03");
        assert_eq!(duration_estimate(119, Lang::De), "119\u{a0}min");
        assert_eq!(duration_estimate(120, Lang::De), "2\u{a0}h");
        assert_eq!(duration_estimate(151, Lang::De), "2,6\u{a0}h");
        assert_eq!(duration_estimate(151, Lang::En), "2.6\u{a0}h");
        assert_eq!(wpm(41.6), "42");
        assert_eq!(wpm(f64::NAN), "0");
    }

    #[test]
    fn chart_point_mapping() {
        let frame = Frame {
            width: 100.0,
            height: 50.0,
            pad: 5.0,
            left: 5.0,
        };
        assert!(chart_points(&[], frame).is_empty());
        assert_eq!(chart_points(&[10.0], frame), [(50.0, 5.0 + 40.0 * 0.5)]);
        assert_eq!(axis_top(&[30.0, 40.0]), 60.0);
        let points = chart_points(&[0.0, 30.0, 60.0], frame);
        assert_eq!(points, [(5.0, 45.0), (50.0, 30.0), (95.0, 15.0)]);
        let wide = Frame {
            left: 25.0,
            ..frame
        };
        assert_eq!(chart_points(&[10.0], wide)[0].0, 60.0);
        assert_eq!(chart_points(&[1.0, 2.0], wide)[0].0, 25.0);
        for (x, y) in chart_points(&[5.0, -3.0, f64::INFINITY, 200.0], frame) {
            assert!(
                (5.0..=95.0).contains(&x) && (5.0..=45.0).contains(&y),
                "{x} {y}"
            );
        }
    }
}
