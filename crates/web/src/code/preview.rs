//! A standalone preview of the code screens on canned data, mounted by the `code-preview` binary, for screenshots before the server's code endpoints exist.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use coding::{Difficulty, LocalizedText, Value, Verdict};
use corpus::Lang;
use leptos::either::EitherOf3;
use leptos::prelude::*;

use super::data::{
    AchievementView, Best, CodeProfile, DomainProgress, DomainSummary, FailingTest, JudgeStatus,
    ProblemSummary, ProblemView, Solve, SubmitResult,
};
use super::screens;
use crate::client::{self, Failure};

#[derive(Debug)]
struct SampleProblem {
    id: &'static str,
    title_de: &'static str,
    title_en: &'static str,
    task_de: &'static str,
    task_en: &'static str,
    difficulty: u8,
    function: &'static str,
    params: &'static [&'static str],
    starter: &'static str,
    target: u64,
}

#[derive(Debug)]
struct SampleDomain {
    id: &'static str,
    de: &'static str,
    en: &'static str,
    problems: &'static [SampleProblem],
}

const SAMPLES: &[SampleDomain] = &[
    SampleDomain {
        id: "math",
        de: "Mathematik",
        en: "Math",
        problems: &[
            SampleProblem {
                id: "circle-area",
                title_de: "Kreisfläche",
                title_en: "Circle area",
                task_de: "Gib die Fläche eines Kreises mit dem Radius `radius` zurück. Nach `import math` steht die Zahl π als `math.pi` bereit.",
                task_en: "Return the area of a circle with the radius `radius`. After `import math`, the number π is available as `math.pi`.",
                difficulty: 1,
                function: "circle_area",
                params: &["radius"],
                starter: "def circle_area(radius):\n    pass\n",
                target: 50,
            },
            SampleProblem {
                id: "factorial",
                title_de: "Fakultät",
                title_en: "Factorial",
                task_de: "Gib die Fakultät von `n` zurück, also das Produkt 1 · 2 · … · n. Die Fakultät von 0 ist 1.",
                task_en: "Return the factorial of `n`, the product 1 · 2 · … · n. The factorial of 0 is 1.",
                difficulty: 1,
                function: "factorial",
                params: &["n"],
                starter: "def factorial(n):\n    pass\n",
                target: 300,
            },
            SampleProblem {
                id: "fibonacci",
                title_de: "Fibonacci-Zahl",
                title_en: "Fibonacci number",
                task_de: "Gib die `n`-te Fibonacci-Zahl zurück. Die Folge beginnt mit 0 und 1, jede weitere Zahl ist die Summe der beiden davor.",
                task_en: "Return the `n`-th Fibonacci number. The sequence starts with 0 and 1, and every further number is the sum of the two before it.",
                difficulty: 2,
                function: "fibonacci",
                params: &["n"],
                starter: "def fibonacci(n):\n    pass\n",
                target: 750,
            },
            SampleProblem {
                id: "gcd",
                title_de: "Größter gemeinsamer Teiler",
                title_en: "Greatest common divisor",
                task_de: "Gib den größten gemeinsamen Teiler von `a` und `b` zurück, ohne `math.gcd`. Das Ergebnis ist nie negativ, und der Teiler von 0 und 0 ist 0.",
                task_en: "Return the greatest common divisor of `a` and `b`, without `math.gcd`. The result is never negative, and the divisor of 0 and 0 is 0.",
                difficulty: 2,
                function: "gcd",
                params: &["a", "b"],
                starter: "def gcd(a, b):\n    pass\n",
                target: 250,
            },
            SampleProblem {
                id: "is-prime",
                title_de: "Primzahltest",
                title_en: "Prime test",
                task_de: "Gib `True` zurück, wenn `n` eine Primzahl ist, sonst `False`. Eine Primzahl ist größer als 1 und nur durch 1 und sich selbst teilbar.",
                task_en: "Return `True` if `n` is a prime number, otherwise `False`. A prime is greater than 1 and divisible only by 1 and itself.",
                difficulty: 3,
                function: "is_prime",
                params: &["n"],
                starter: "def is_prime(n):\n    pass\n",
                target: 400,
            },
        ],
    },
    SampleDomain {
        id: "strings",
        de: "Zeichenketten",
        en: "Strings",
        problems: &[
            SampleProblem {
                id: "count-vowels",
                title_de: "Vokale zählen",
                title_en: "Count vowels",
                task_de: "Gib zurück, wie viele Vokale `text` enthält. Vokale sind a, e, i, o, u und die Umlaute ä, ö, ü, groß oder klein geschrieben.",
                task_en: "Return how many vowels `text` holds. Vowels are a, e, i, o, u and the umlauts ä, ö, ü, in upper or lower case.",
                difficulty: 1,
                function: "count_vowels",
                params: &["text"],
                starter: "def count_vowels(text):\n    pass\n",
                target: 450,
            },
            SampleProblem {
                id: "reverse",
                title_de: "Text umdrehen",
                title_en: "Reverse a text",
                task_de: "Gib `text` rückwärts zurück.",
                task_en: "Return `text` backwards.",
                difficulty: 1,
                function: "reverse",
                params: &["text"],
                starter: "def reverse(text):\n    pass\n",
                target: 50,
            },
            SampleProblem {
                id: "word-count",
                title_de: "Wörter zählen",
                title_en: "Count words",
                task_de: "Gib zurück, wie viele Wörter `text` enthält. Wörter sind durch Leerzeichen getrennt, auch durch mehrere.",
                task_en: "Return how many words `text` holds. Words are separated by spaces, also by several.",
                difficulty: 1,
                function: "word_count",
                params: &["text"],
                starter: "def word_count(text):\n    pass\n",
                target: 50,
            },
            SampleProblem {
                id: "is-palindrome",
                title_de: "Palindrom",
                title_en: "Palindrome",
                task_de: "Gib `True` zurück, wenn `text` vorwärts und rückwärts gleich lautet, sonst `False`. Groß- und Kleinschreibung zählen nicht.",
                task_en: "Return `True` if `text` reads the same forwards and backwards, otherwise `False`. Upper and lower case do not matter.",
                difficulty: 2,
                function: "is_palindrome",
                params: &["text"],
                starter: "def is_palindrome(text):\n    pass\n",
                target: 90,
            },
            SampleProblem {
                id: "caesar",
                title_de: "Caesar-Verschiebung",
                title_en: "Caesar shift",
                task_de: "Verschiebe jeden Buchstaben von a bis z und von A bis Z in `text` um `shift` Stellen im Alphabet, nach z geht es bei a weiter. Alle anderen Zeichen bleiben gleich. `shift` kann negativ sein.",
                task_en: "Shift every letter from a to z and from A to Z in `text` by `shift` places in the alphabet, wrapping from z to a. Every other character stays the same. `shift` can be negative.",
                difficulty: 3,
                function: "caesar",
                params: &["text", "shift"],
                starter: "def caesar(text, shift):\n    pass\n",
                target: 1400,
            },
        ],
    },
    SampleDomain {
        id: "lists",
        de: "Listen",
        en: "Lists",
        problems: &[
            SampleProblem {
                id: "maximum",
                title_de: "Größte Zahl",
                title_en: "Largest number",
                task_de: "Gib die größte Zahl in `numbers` zurück, ohne `max`. Die Liste ist nie leer.",
                task_en: "Return the largest number in `numbers`, without `max`. The list is never empty.",
                difficulty: 1,
                function: "maximum",
                params: &["numbers"],
                starter: "def maximum(numbers):\n    pass\n",
                target: 150,
            },
            SampleProblem {
                id: "total",
                title_de: "Summe",
                title_en: "Sum",
                task_de: "Gib die Summe aller Zahlen in `numbers` zurück, ohne `sum`. Die Summe einer leeren Liste ist 0.",
                task_en: "Return the sum of all numbers in `numbers`, without `sum`. The sum of an empty list is 0.",
                difficulty: 1,
                function: "total",
                params: &["numbers"],
                starter: "def total(numbers):\n    pass\n",
                target: 150,
            },
            SampleProblem {
                id: "unique",
                title_de: "Doppelte entfernen",
                title_en: "Remove duplicates",
                task_de: "Gib eine neue Liste zurück, die jedes Element von `items` nur einmal enthält, in der Reihenfolge seines ersten Auftretens.",
                task_en: "Return a new list that holds every element of `items` once, in the order of its first appearance.",
                difficulty: 2,
                function: "unique",
                params: &["items"],
                starter: "def unique(items):\n    pass\n",
                target: 250,
            },
            SampleProblem {
                id: "binary-search",
                title_de: "Binäre Suche",
                title_en: "Binary search",
                task_de: "`numbers` ist aufsteigend sortiert und enthält keine Zahl doppelt. Gib die Position von `target` in `numbers` zurück, oder -1, wenn die Zahl fehlt. Halbiere dazu den Suchbereich in jedem Schritt.",
                task_en: "`numbers` is sorted in ascending order and holds no number twice. Return the position of `target` in `numbers`, or -1 if the number is missing. Halve the search range in every step.",
                difficulty: 3,
                function: "binary_search",
                params: &["numbers", "target"],
                starter: "def binary_search(numbers, target):\n    pass\n",
                target: 350,
            },
            SampleProblem {
                id: "merge",
                title_de: "Sortierte Listen zusammenführen",
                title_en: "Merge sorted lists",
                task_de: "`left` und `right` sind aufsteigend sortiert. Gib eine aufsteigend sortierte Liste mit allen Elementen beider Listen zurück, ohne `sorted` und ohne `sort`.",
                task_en: "`left` and `right` are sorted in ascending order. Return a list sorted in ascending order with every element of both lists, without `sorted` and without `sort`.",
                difficulty: 3,
                function: "merge",
                params: &["left", "right"],
                starter: "def merge(left, right):\n    pass\n",
                target: 650,
            },
        ],
    },
];

fn text(de: &str, en: &str) -> LocalizedText {
    LocalizedText {
        de: String::from(de),
        en: String::from(en),
    }
}

fn level(n: u8) -> Difficulty {
    Difficulty::try_from(n).unwrap_or(Difficulty::One)
}

/// The canned bests: the first two problems of the first domain are solved, one of them within its target.
fn domains() -> Vec<DomainSummary> {
    SAMPLES
        .iter()
        .enumerate()
        .map(|(d, domain)| DomainSummary {
            id: domain.id.parse().expect("sample domain ids are slugs"),
            name: text(domain.de, domain.en),
            problems: domain
                .problems
                .iter()
                .enumerate()
                .map(|(p, problem)| ProblemSummary {
                    id: problem.id.parse().expect("sample problem ids are slugs"),
                    title: text(problem.title_de, problem.title_en),
                    difficulty: level(problem.difficulty),
                    target_instructions: problem.target,
                    best: match (d, p) {
                        (0, 0) => Some(Best {
                            time_ms: 83_400,
                            instructions: 42,
                        }),
                        (0, 1) => Some(Best {
                            time_ms: 151_900,
                            instructions: 1_284,
                        }),
                        (1, 0) => Some(Best {
                            time_ms: 47_200,
                            instructions: 18,
                        }),
                        _ => None,
                    },
                })
                .collect(),
        })
        .collect()
}

fn problem(d: usize, p: usize) -> Option<ProblemView> {
    let domain = SAMPLES.get(d)?;
    let problem = domain.problems.get(p)?;
    Some(ProblemView {
        domain: domain.id.parse().ok()?,
        id: problem.id.parse().ok()?,
        title: text(problem.title_de, problem.title_en),
        task: text(problem.task_de, problem.task_en),
        difficulty: level(problem.difficulty),
        function: String::from(problem.function),
        params: problem.params.iter().map(|&p| String::from(p)).collect(),
        starter: String::from(problem.starter),
        target_instructions: problem.target,
    })
}

fn profile() -> CodeProfile {
    let achievement =
        |de: &str, en: &str, cde: &str, cen: &str, earned_ms: Option<u64>| AchievementView {
            title: text(de, en),
            condition: text(cde, cen),
            earned_ms,
        };
    CodeProfile {
        domains: SAMPLES
            .iter()
            .zip([(2, 1), (1, 1), (0, 0)])
            .map(|(d, (solved, efficient))| DomainProgress {
                name: text(d.de, d.en),
                solved,
                efficient,
                total: d.problems.len() as u32,
            })
            .collect(),
        achievements: alloc::vec![
            achievement(
                "Erste Lösung",
                "First solve",
                "Löse eine Aufgabe.",
                "Solve any problem.",
                Some(1_765_500_000_000)
            ),
            achievement(
                "Mathematik: erste Lösung",
                "Math: first solve",
                "Löse eine Aufgabe aus Mathematik.",
                "Solve a problem of Math.",
                Some(1_765_500_000_000)
            ),
            achievement(
                "Mathematik: Grundlagen",
                "Math: basics",
                "Löse jede Aufgabe der Schwierigkeit 1 aus Mathematik.",
                "Solve every difficulty 1 problem of Math.",
                None
            ),
            achievement(
                "Auf Anhieb",
                "First try",
                "Löse eine Aufgabe mit der ersten Einreichung.",
                "Solve a problem with the first submission.",
                None
            ),
        ],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Canned {
    Accepted,
    Wrong,
    Compile,
    Runtime,
    Crash,
    Time,
    Memory,
    JudgeError,
    Network,
}

impl Canned {
    const ALL: [Self; 9] = [
        Self::Accepted,
        Self::Wrong,
        Self::Compile,
        Self::Runtime,
        Self::Crash,
        Self::Time,
        Self::Memory,
        Self::JudgeError,
        Self::Network,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Wrong => "wrong",
            Self::Compile => "compile",
            Self::Runtime => "runtime",
            Self::Crash => "crash",
            Self::Time => "time",
            Self::Memory => "memory",
            Self::JudgeError => "judge-error",
            Self::Network => "network",
        }
    }

    fn answer(self, elapsed_ms: u64) -> client::Result<SubmitResult> {
        let failing = || {
            Some(FailingTest {
                args: alloc::vec![Value::Float(2.5)],
                expected: Value::Float(19.634_954_084_936_208),
            })
        };
        let (verdict, failing) = match self {
            Self::Accepted => (Verdict::Accepted { instructions: 37 }, None),
            Self::Wrong => (
                Verdict::WrongAnswer {
                    test: 2,
                    got: Value::Float(19.63),
                },
                failing(),
            ),
            Self::Compile => (
                Verdict::CompileError {
                    line: Some(3),
                    message: String::from("invalid syntax"),
                },
                None,
            ),
            Self::Runtime => (
                Verdict::RuntimeError {
                    test: Some(1),
                    kind: String::from("ZeroDivisionError"),
                    message: String::from("division by zero"),
                },
                failing(),
            ),
            Self::Crash => (
                Verdict::RuntimeError {
                    test: None,
                    kind: String::from("crash"),
                    message: String::new(),
                },
                None,
            ),
            Self::Time => (Verdict::TimeLimit, None),
            Self::Memory => (Verdict::MemoryLimit, None),
            Self::JudgeError => (
                Verdict::JudgeError {
                    reason: String::from("judge unavailable"),
                },
                None,
            ),
            Self::Network => return Err(Failure::Network),
        };
        let solved = matches!(verdict, Verdict::Accepted { .. }).then_some(Solve {
            time_ms: elapsed_ms,
            instructions: 37,
        });
        let earned = if solved.is_some() {
            alloc::vec![text("Mathematik: Grundlagen", "Math: basics")]
        } else {
            Vec::new()
        };
        Ok(SubmitResult {
            verdict,
            failing,
            solved,
            earned,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Home,
    Problem(usize, usize),
    Profile,
}

/// The preview page: a control bar and the chosen code screen.
pub fn code_preview() -> impl IntoView {
    let lang = RwSignal::new(Lang::De);
    let judge = RwSignal::new(JudgeStatus::Ready);
    let shown = RwSignal::new(Shown::Home);
    let next = RwSignal::new(Canned::Accepted);
    let lang_signal = Signal::derive(move || lang.get());
    let judge_signal = Signal::derive(move || judge.get());
    let submit = move |attempt: super::data::Attempt| {
        let canned = next.get_untracked();
        async move { canned.answer(attempt.elapsed_ms) }
    };
    let index_of = SAMPLES
        .iter()
        .enumerate()
        .flat_map(|(d, domain)| {
            domain
                .problems
                .iter()
                .enumerate()
                .map(move |(p, problem)| (domain.id, problem.id, d, p))
        })
        .collect::<Vec<_>>();
    let open = Callback::new(move |(domain, id): (coding::DomainId, coding::ProblemId)| {
        if let Some(&(_, _, d, p)) = index_of
            .iter()
            .find(|(dd, pp, _, _)| *dd == domain.as_str() && *pp == id.as_str())
        {
            shown.set(Shown::Problem(d, p));
        }
    });
    let back = Callback::new(move |()| shown.set(Shown::Home));
    let canned_buttons = Canned::ALL
        .into_iter()
        .map(|canned| {
            view! {
                <button
                    class="lang-option"
                    data-canned=canned.name()
                    aria-pressed=move || (next.get() == canned).to_string()
                    on:click=move |_| next.set(canned)
                >
                    {canned.name()}
                </button>
            }
        })
        .collect_view();
    let body = move || match shown.get() {
        Shown::Home => EitherOf3::A(untrack(|| {
            screens::home(lang_signal, domains(), judge_signal, open)
        })),
        Shown::Problem(d, p) => EitherOf3::B(problem(d, p).map(|view| {
            untrack(|| screens::problem_screen(lang_signal, view, judge_signal, submit, back))
        })),
        Shown::Profile => EitherOf3::C(view! {
            <main class="page">{untrack(|| screens::profile_part(lang_signal, profile()))}</main>
        }),
    };
    view! {
        <header class="top preview-bar">
            <div class="lang" role="group">
                <button class="lang-option" id="preview-de" aria-pressed=move || (lang.get() == Lang::De).to_string() on:click=move |_| lang.set(Lang::De)>"DE"</button>
                <button class="lang-option" id="preview-en" aria-pressed=move || (lang.get() == Lang::En).to_string() on:click=move |_| lang.set(Lang::En)>"EN"</button>
            </div>
            <div class="lang" role="group">
                <button class="lang-option" id="preview-home" on:click=move |_| shown.set(Shown::Home)>"home"</button>
                <button class="lang-option" id="preview-profile" on:click=move |_| shown.set(Shown::Profile)>"profile"</button>
                <button
                    class="lang-option"
                    id="preview-judge"
                    aria-pressed=move || (judge.get() == JudgeStatus::Unavailable).to_string()
                    on:click=move |_| judge.update(|j| *j = if *j == JudgeStatus::Ready { JudgeStatus::Unavailable } else { JudgeStatus::Ready })
                >
                    "judge down"
                </button>
            </div>
            <div class="lang" role="group">{canned_buttons}</div>
        </header>
        {body}
    }
}
