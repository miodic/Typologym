use std::fs;
use std::path::{Path, PathBuf};

use coding::{Domain, Problem};

const CORE_DOMAINS: [&str; 3] = ["math", "strings", "lists"];
const PROBLEMS_PER_CORE_DOMAIN: usize = 5;

fn problems_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../problems")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn read_domain(dir: &Path) -> (Domain, Vec<(PathBuf, Problem)>) {
    let manifest = dir.join("domain.toml");
    let domain: Domain =
        toml::from_str(&read(&manifest)).unwrap_or_else(|e| panic!("{}: {e}", manifest.display()));
    let mut problems = Vec::new();
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .path();
        if path.extension().is_none_or(|ext| ext != "toml")
            || path.file_name().is_some_and(|name| name == "domain.toml")
        {
            continue;
        }
        let problem: Problem =
            toml::from_str(&read(&path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        problems.push((path, problem));
    }
    problems.sort_by(|a, b| a.0.cmp(&b.0));
    (domain, problems)
}

fn domain_dirs() -> Vec<PathBuf> {
    let root = problems_dir();
    let entries = fs::read_dir(&root).unwrap_or_else(|e| panic!("{}: {e}", root.display()));
    let mut dirs: Vec<PathBuf> = entries
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
                .path()
        })
        .filter(|path| path.join("domain.toml").is_file())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "{} holds a code domain", root.display());
    dirs
}

struct DomainFiles {
    dir: PathBuf,
    domain: Domain,
    problems: Vec<(PathBuf, Problem)>,
}

fn all() -> Vec<DomainFiles> {
    domain_dirs()
        .into_iter()
        .map(|dir| {
            let (domain, problems) = read_domain(&dir);
            DomainFiles {
                dir,
                domain,
                problems,
            }
        })
        .collect()
}

#[test]
fn problem_files_parse() {
    let mut functions = Vec::new();
    let mut names = Vec::new();
    for DomainFiles {
        dir,
        domain,
        problems,
    } in all()
    {
        let name = dir.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            domain.id.as_str(),
            name,
            "{}: id matches its directory",
            dir.display()
        );
        if CORE_DOMAINS.contains(&name) {
            assert_eq!(
                problems.len(),
                PROBLEMS_PER_CORE_DOMAIN,
                "the core domain {name} holds {PROBLEMS_PER_CORE_DOMAIN} problems"
            );
        } else {
            assert!(!problems.is_empty(), "{name} holds a problem");
        }
        names.push(name.to_owned());
        for (path, problem) in problems {
            let shown = path.display();
            assert_eq!(
                problem.domain, domain.id,
                "{shown}: domain matches its directory"
            );
            assert_eq!(
                path.file_stem().unwrap().to_str().unwrap(),
                problem.id.as_str(),
                "{shown}: file name is the id"
            );
            let solution = path
                .parent()
                .unwrap()
                .join("solutions")
                .join(format!("{}.py", problem.id));
            let reference = read(&solution);
            let signature = format!("def {}({}):", problem.function, problem.params.join(", "));
            assert!(
                problem.starter.starts_with(&signature),
                "{shown}: starter opens with `{signature}`"
            );
            assert!(
                reference.contains(&signature),
                "{}: has `{signature}`",
                solution.display()
            );
            for text in [&problem.title, &problem.task] {
                assert!(
                    !text.de.trim().is_empty() && !text.en.trim().is_empty(),
                    "{shown}"
                );
            }
            assert!(problem.target_instructions > 0, "{shown}");
            for (idx, test) in problem.tests.iter().enumerate() {
                assert_eq!(
                    test.args.len(),
                    problem.params.len(),
                    "{shown}: arity of test {idx}"
                );
            }
            functions.push(problem.function);
        }
    }
    for core in CORE_DOMAINS {
        assert!(
            names.iter().any(|name| name == core),
            "the core domain {core} exists"
        );
    }
    functions.sort();
    let count = functions.len();
    functions.dedup();
    assert_eq!(functions.len(), count, "function names are unique");
}

#[test]
fn tests_are_small() {
    for DomainFiles { problems, .. } in all() {
        for (path, problem) in problems {
            let shown = path.display();
            assert!(
                (3..=6).contains(&problem.tests.len()),
                "{shown}: 3 to 6 tests"
            );
            assert!(
                problem.tests.iter().any(|t| t.edge),
                "{shown}: an edge case"
            );
        }
    }
}
