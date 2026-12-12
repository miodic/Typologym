use std::fs;
use std::path::{Path, PathBuf};

use coding::{Domain, Problem};

const DOMAINS: [&str; 3] = ["math", "strings", "lists"];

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

fn all() -> Vec<(Domain, Vec<(PathBuf, Problem)>)> {
    DOMAINS
        .iter()
        .map(|name| read_domain(&problems_dir().join(name)))
        .collect()
}

#[test]
fn problem_files_parse() {
    let mut functions = Vec::new();
    for (name, (domain, problems)) in DOMAINS.iter().zip(all()) {
        assert_eq!(domain.id.as_str(), *name);
        assert_eq!(problems.len(), 5, "{name} holds five problems");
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
    functions.sort();
    let count = functions.len();
    functions.dedup();
    assert_eq!(functions.len(), count, "function names are unique");
}

#[test]
fn tests_are_small() {
    for (_, problems) in all() {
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
