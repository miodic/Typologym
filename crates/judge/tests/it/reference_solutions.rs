use std::fs;
use std::path::Path;

use super::*;

const CORE_DOMAINS: [&str; 3] = ["math", "strings", "lists"];

fn reference_problems() -> Vec<(Problem, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../problems");
    let mut found = Vec::new();
    for domain in fs::read_dir(&root).expect("the problems directory is readable") {
        let domain = domain.expect("the problems directory is readable").path();
        if !domain.join("domain.toml").is_file() {
            continue;
        }
        for file in fs::read_dir(&domain).expect("the domain directory is readable") {
            let file = file.expect("the domain directory is readable").path();
            let is_problem = file.extension().is_some_and(|ext| ext == "toml")
                && file.file_name().is_some_and(|name| name != "domain.toml");
            if !is_problem {
                continue;
            }
            let source = fs::read_to_string(&file).expect("the problem file is readable");
            let problem: Problem = toml::from_str(&source).expect("the problem file parses");
            let solution = domain.join("solutions").join(format!("{}.py", problem.id));
            let code =
                fs::read_to_string(&solution).expect("every problem has a reference solution");
            found.push((problem, code));
        }
    }
    found
}

#[test]
fn reference_solutions_pass() {
    let problems = reference_problems();
    for core in CORE_DOMAINS {
        let count = problems
            .iter()
            .filter(|(problem, _)| problem.domain.as_str() == core)
            .count();
        assert_eq!(count, 5, "the core domain {core} holds five problems");
    }
    for (problem, _) in &problems {
        assert!(
            (3..=6).contains(&problem.tests.len()),
            "{}/{}: 3 to 6 tests",
            problem.domain,
            problem.id
        );
    }
    let sandbox = sandbox();
    std::thread::scope(|scope| {
        for (problem, code) in &problems {
            let sandbox = &sandbox;
            scope.spawn(move || {
                let verdict = submit(sandbox, code, problem);
                let Verdict::Accepted { instructions } = verdict else {
                    panic!("{}/{}: {verdict:?}", problem.domain, problem.id);
                };
                eprintln!(
                    "reference problem={}/{} instructions={instructions} target={}",
                    problem.domain, problem.id, problem.target_instructions
                );
                assert!(
                    instructions <= problem.target_instructions,
                    "{}/{}: {instructions} instructions exceed the target {}",
                    problem.domain,
                    problem.id,
                    problem.target_instructions
                );
            });
        }
    });
}
