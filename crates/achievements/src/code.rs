use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use coding::{Difficulty, DomainId, Problem, ProblemId};

use crate::text::localized;
use crate::{Achievement, AchievementId, LocalizedText};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeCounts {
    pub solved: BTreeSet<(DomainId, ProblemId)>,
    pub efficient: BTreeSet<(DomainId, ProblemId)>,
    pub first_try: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemRef {
    pub domain: DomainId,
    pub id: ProblemId,
    pub difficulty: Difficulty,
}

impl From<&Problem> for ProblemRef {
    fn from(problem: &Problem) -> Self {
        Self {
            domain: problem.domain.clone(),
            id: problem.id.clone(),
            difficulty: problem.difficulty,
        }
    }
}

#[must_use]
pub fn code_achievements(
    problems: &[ProblemRef],
    domain_names: &[(DomainId, LocalizedText)],
) -> Vec<Achievement> {
    rules(problems)
        .into_iter()
        .map(|rule| rule.achievement(domain_names))
        .collect()
}

#[must_use]
pub fn earned_code(problems: &[ProblemRef], counts: &CodeCounts) -> Vec<AchievementId> {
    rules(problems)
        .into_iter()
        .filter(|rule| rule.holds(problems, counts))
        .map(|rule| rule.id())
        .collect()
}

const FIRST_TRY_MANY: u32 = 5;

#[derive(Debug, Clone, Copy)]
enum Rule<'a> {
    FirstSolve,
    DomainFirst(&'a DomainId),
    DomainBasics(&'a DomainId),
    DomainMaster(&'a DomainId),
    DomainEfficient(&'a DomainId),
    FirstTry,
    FirstTryMany,
    AllDomains,
    FullSet,
}

fn rules(problems: &[ProblemRef]) -> Vec<Rule<'_>> {
    let mut domains: Vec<&DomainId> = Vec::new();
    for problem in problems {
        if !domains.contains(&&problem.domain) {
            domains.push(&problem.domain);
        }
    }
    let mut rules = vec![Rule::FirstSolve];
    for domain in domains {
        rules.push(Rule::DomainFirst(domain));
        let has_basics = problems
            .iter()
            .any(|p| &p.domain == domain && p.difficulty == Difficulty::One);
        if has_basics {
            rules.push(Rule::DomainBasics(domain));
        }
        rules.push(Rule::DomainMaster(domain));
        rules.push(Rule::DomainEfficient(domain));
    }
    rules.extend([
        Rule::FirstTry,
        Rule::FirstTryMany,
        Rule::AllDomains,
        Rule::FullSet,
    ]);
    rules
}

fn contains(set: &BTreeSet<(DomainId, ProblemId)>, problem: &ProblemRef) -> bool {
    set.iter()
        .any(|(domain, id)| *domain == problem.domain && *id == problem.id)
}

fn in_domain<'a>(
    problems: &'a [ProblemRef],
    domain: &'a DomainId,
) -> impl Iterator<Item = &'a ProblemRef> {
    problems.iter().filter(move |p| p.domain == *domain)
}

impl Rule<'_> {
    fn id(self) -> AchievementId {
        AchievementId::from(match self {
            Self::FirstSolve => String::from("first-solve"),
            Self::DomainFirst(domain) => format!("{domain}-first"),
            Self::DomainBasics(domain) => format!("{domain}-basics"),
            Self::DomainMaster(domain) => format!("{domain}-master"),
            Self::DomainEfficient(domain) => format!("{domain}-efficient"),
            Self::FirstTry => String::from("first-try"),
            Self::FirstTryMany => format!("first-try-{FIRST_TRY_MANY}"),
            Self::AllDomains => String::from("all-domains"),
            Self::FullSet => String::from("full-set"),
        })
    }

    fn holds(self, problems: &[ProblemRef], counts: &CodeCounts) -> bool {
        let solved = |p: &ProblemRef| contains(&counts.solved, p);
        match self {
            Self::FirstSolve => problems.iter().any(solved),
            Self::DomainFirst(domain) => in_domain(problems, domain).any(solved),
            Self::DomainBasics(domain) => in_domain(problems, domain)
                .filter(|p| p.difficulty == Difficulty::One)
                .all(solved),
            Self::DomainMaster(domain) => in_domain(problems, domain).all(solved),
            Self::DomainEfficient(domain) => {
                in_domain(problems, domain).all(|p| contains(&counts.efficient, p))
            }
            Self::FirstTry => counts.first_try >= 1,
            Self::FirstTryMany => counts.first_try >= FIRST_TRY_MANY,
            Self::AllDomains => problems
                .iter()
                .all(|p| in_domain(problems, &p.domain).any(solved)),
            Self::FullSet => problems.iter().all(solved),
        }
    }

    fn achievement(self, domain_names: &[(DomainId, LocalizedText)]) -> Achievement {
        let named = |domain: &DomainId| {
            domain_names
                .iter()
                .find(|(id, _)| id == domain)
                .map_or_else(
                    || LocalizedText {
                        de: String::from(domain.as_str()),
                        en: String::from(domain.as_str()),
                    },
                    |(_, name)| name.clone(),
                )
        };
        let fixed =
            |title: [&str; 2], condition: [&str; 2]| (localized(title), localized(condition));
        let (title, condition) = match self {
            Self::FirstSolve => fixed(
                ["Erste Lösung", "First solve"],
                ["Löse eine Aufgabe.", "Solve a problem."],
            ),
            Self::DomainFirst(domain) => {
                let name = named(domain);
                (
                    LocalizedText {
                        de: format!("{}: erste Lösung", name.de),
                        en: format!("{}: first solve", name.en),
                    },
                    LocalizedText {
                        de: format!("Löse eine Aufgabe aus {}.", name.de),
                        en: format!("Solve a problem of {}.", name.en),
                    },
                )
            }
            Self::DomainBasics(domain) => {
                let name = named(domain);
                (
                    LocalizedText {
                        de: format!("{}: Grundlagen", name.de),
                        en: format!("{}: basics", name.en),
                    },
                    LocalizedText {
                        de: format!("Löse jede Aufgabe der Schwierigkeit 1 aus {}.", name.de),
                        en: format!("Solve every difficulty 1 problem of {}.", name.en),
                    },
                )
            }
            Self::DomainMaster(domain) => {
                let name = named(domain);
                (
                    LocalizedText {
                        de: format!("{}: gemeistert", name.de),
                        en: format!("{}: mastered", name.en),
                    },
                    LocalizedText {
                        de: format!("Löse jede Aufgabe aus {}.", name.de),
                        en: format!("Solve every problem of {}.", name.en),
                    },
                )
            }
            Self::DomainEfficient(domain) => {
                let name = named(domain);
                (
                    LocalizedText {
                        de: format!("{}: effizient", name.de),
                        en: format!("{}: efficient", name.en),
                    },
                    LocalizedText {
                        de: format!(
                            "Löse jede Aufgabe aus {} mit höchstens ihrer Zielzahl an Instruktionen.",
                            name.de
                        ),
                        en: format!(
                            "Solve every problem of {} within its target instructions.",
                            name.en
                        ),
                    },
                )
            }
            Self::FirstTry => fixed(
                ["Auf Anhieb", "First try"],
                [
                    "Löse eine Aufgabe mit der ersten Abgabe.",
                    "Solve a problem with the first submission.",
                ],
            ),
            Self::FirstTryMany => fixed(
                ["Fünfmal auf Anhieb", "Five first tries"],
                [
                    "Löse fünf Aufgaben jeweils mit der ersten Abgabe.",
                    "Solve five problems with their first submission.",
                ],
            ),
            Self::AllDomains => fixed(
                ["Vielseitig", "All-rounder"],
                [
                    "Löse eine Aufgabe in jedem Bereich.",
                    "Solve a problem in every domain.",
                ],
            ),
            Self::FullSet => fixed(
                ["Alles gelöst", "Full set"],
                ["Löse jede Aufgabe.", "Solve every problem."],
            ),
        };
        Achievement {
            id: self.id(),
            title,
            condition,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_achievements;

    fn problem(domain: &str, id: &str, difficulty: Difficulty) -> ProblemRef {
        ProblemRef {
            domain: domain.parse().unwrap(),
            id: id.parse().unwrap(),
            difficulty,
        }
    }

    fn set() -> Vec<ProblemRef> {
        vec![
            problem("math", "gcd", Difficulty::Two),
            problem("math", "factorial", Difficulty::One),
            problem("lists", "total", Difficulty::One),
            problem("lists", "merge", Difficulty::Three),
            problem("lists", "maximum", Difficulty::One),
        ]
    }

    fn names() -> Vec<(DomainId, LocalizedText)> {
        let name = |de: &str, en: &str| LocalizedText {
            de: de.into(),
            en: en.into(),
        };
        vec![
            ("lists".parse().unwrap(), name("Listen", "Lists")),
            ("math".parse().unwrap(), name("Mathematik", "Math")),
        ]
    }

    fn key(domain: &str, id: &str) -> (DomainId, ProblemId) {
        (domain.parse().unwrap(), id.parse().unwrap())
    }

    fn ids(list: &[AchievementId]) -> Vec<&str> {
        list.iter().map(AchievementId::as_str).collect()
    }

    #[test]
    fn code_generated() {
        let achievements = code_achievements(&set(), &names());
        let generated: Vec<&str> = achievements.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            generated,
            [
                "first-solve",
                "math-first",
                "math-basics",
                "math-master",
                "math-efficient",
                "lists-first",
                "lists-basics",
                "lists-master",
                "lists-efficient",
                "first-try",
                "first-try-5",
                "all-domains",
                "full-set",
            ]
        );
        let math_first = &achievements[1];
        assert!(math_first.title.de.contains("Mathematik"), "{math_first:?}");
        assert!(math_first.title.en.contains("Math"), "{math_first:?}");
        assert!(
            math_first.condition.de.contains("Mathematik"),
            "{math_first:?}"
        );
    }

    #[test]
    fn basics_needs_a_difficulty_one_problem() {
        let problems = [problem("hard", "x", Difficulty::Three)];
        let achievements = code_achievements(&problems, &[]);
        assert!(achievements.iter().all(|a| a.id.as_str() != "hard-basics"));
        assert!(
            achievements[1].title.en.contains("hard"),
            "the id names an unnamed domain"
        );
    }

    #[test]
    fn code_table() {
        type Set = fn(&mut CodeCounts);
        let rows: [(&str, Set, Set); 13] = [
            (
                "first-solve",
                |_| {},
                |c| {
                    c.solved.insert(key("lists", "merge"));
                },
            ),
            (
                "math-first",
                |c| {
                    c.solved.insert(key("lists", "merge"));
                },
                |c| {
                    c.solved.insert(key("math", "gcd"));
                },
            ),
            (
                "math-basics",
                |c| {
                    c.solved.insert(key("math", "gcd"));
                },
                |c| {
                    c.solved.insert(key("math", "factorial"));
                },
            ),
            (
                "math-master",
                |c| {
                    c.solved.insert(key("math", "factorial"));
                },
                |c| {
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("math", "gcd"));
                },
            ),
            (
                "math-efficient",
                |c| {
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("math", "gcd"));
                    c.efficient.insert(key("math", "gcd"));
                },
                |c| {
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("math", "gcd"));
                    c.efficient.insert(key("math", "gcd"));
                    c.efficient.insert(key("math", "factorial"));
                },
            ),
            (
                "lists-first",
                |c| {
                    c.solved.insert(key("math", "gcd"));
                },
                |c| {
                    c.solved.insert(key("lists", "total"));
                },
            ),
            (
                "lists-basics",
                |c| {
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "merge"));
                },
                |c| {
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "maximum"));
                },
            ),
            (
                "lists-master",
                |c| {
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "maximum"));
                },
                |c| {
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "maximum"));
                    c.solved.insert(key("lists", "merge"));
                },
            ),
            (
                "lists-efficient",
                |c| {
                    c.efficient.insert(key("lists", "total"));
                    c.efficient.insert(key("lists", "maximum"));
                },
                |c| {
                    c.efficient.insert(key("lists", "total"));
                    c.efficient.insert(key("lists", "maximum"));
                    c.efficient.insert(key("lists", "merge"));
                },
            ),
            ("first-try", |c| c.first_try = 0, |c| c.first_try = 1),
            ("first-try-5", |c| c.first_try = 4, |c| c.first_try = 5),
            (
                "all-domains",
                |c| {
                    c.solved.insert(key("math", "gcd"));
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("other", "gone"));
                },
                |c| {
                    c.solved.insert(key("math", "gcd"));
                    c.solved.insert(key("lists", "merge"));
                },
            ),
            (
                "full-set",
                |c| {
                    c.solved.insert(key("math", "gcd"));
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "merge"));
                },
                |c| {
                    c.solved.insert(key("math", "gcd"));
                    c.solved.insert(key("math", "factorial"));
                    c.solved.insert(key("lists", "total"));
                    c.solved.insert(key("lists", "merge"));
                    c.solved.insert(key("lists", "maximum"));
                },
            ),
        ];
        for (id, below, at) in rows {
            let mut counts = CodeCounts::default();
            below(&mut counts);
            assert!(
                !ids(&earned_code(&set(), &counts)).contains(&id),
                "{id} below"
            );
            let mut counts = CodeCounts::default();
            at(&mut counts);
            assert!(ids(&earned_code(&set(), &counts)).contains(&id), "{id} at");
        }
        let generated: BTreeSet<AchievementId> = code_achievements(&set(), &names())
            .into_iter()
            .map(|a| a.id)
            .collect();
        let listed: BTreeSet<&str> = rows.iter().map(|row| row.0).collect();
        assert_eq!(
            generated
                .iter()
                .map(AchievementId::as_str)
                .collect::<BTreeSet<_>>(),
            listed
        );
    }

    #[test]
    fn ids_unique() {
        let mut all: Vec<AchievementId> = text_achievements().into_iter().map(|a| a.id).collect();
        all.extend(
            code_achievements(&set(), &names())
                .into_iter()
                .map(|a| a.id),
        );
        let unique: BTreeSet<&AchievementId> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn texts_present() {
        let mut all = text_achievements();
        all.extend(code_achievements(&set(), &names()));
        for a in all {
            for text in [&a.title, &a.condition] {
                assert!(
                    !text.de.trim().is_empty() && !text.en.trim().is_empty(),
                    "{}",
                    a.id
                );
            }
        }
    }
}
