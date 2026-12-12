use api::{
    AchievementState, CodeDomainProgress, CodeDomainSummary, CodeProfile, FailingTest,
    ProblemSummary, ProblemView, Verdict,
};
use coding::Problem;

use crate::ProblemSet;
use crate::store::CodeBests;

pub(crate) fn summaries(problems: &ProblemSet, bests: &CodeBests) -> Vec<CodeDomainSummary> {
    problems
        .code_domains()
        .iter()
        .map(|code| CodeDomainSummary {
            domain: code.domain.clone(),
            problems: code
                .problems
                .iter()
                .map(|problem| ProblemSummary {
                    id: problem.id.clone(),
                    title: problem.title.clone(),
                    difficulty: problem.difficulty,
                    target_instructions: problem.target_instructions,
                    best: bests
                        .get(&(problem.domain.clone(), problem.id.clone()))
                        .copied(),
                })
                .collect(),
        })
        .collect()
}

pub(crate) fn view(problem: &Problem) -> ProblemView {
    ProblemView {
        domain: problem.domain.clone(),
        id: problem.id.clone(),
        title: problem.title.clone(),
        task: problem.task.clone(),
        difficulty: problem.difficulty,
        function: problem.function.clone(),
        params: problem.params.clone(),
        starter: problem.starter.clone(),
        target_instructions: problem.target_instructions,
        tests: u32::try_from(problem.tests.len()).unwrap_or(u32::MAX),
    }
}

pub(crate) fn profile(
    problems: &ProblemSet,
    bests: &CodeBests,
    achievements: Vec<AchievementState>,
) -> CodeProfile {
    let domains = problems
        .code_domains()
        .iter()
        .map(|code| {
            let bests: Vec<_> = code
                .problems
                .iter()
                .filter_map(|problem| {
                    let best = bests.get(&(problem.domain.clone(), problem.id.clone()))?;
                    Some((problem.id.clone(), *best))
                })
                .collect();
            CodeDomainProgress {
                domain: code.domain.id.clone(),
                solved: u32::try_from(bests.len()).unwrap_or(u32::MAX),
                total: u32::try_from(code.problems.len()).unwrap_or(u32::MAX),
                bests,
            }
        })
        .collect();
    CodeProfile {
        domains,
        achievements,
    }
}

pub(crate) fn failing(problem: &Problem, verdict: &Verdict) -> Option<FailingTest> {
    let test = match verdict {
        Verdict::WrongAnswer { test, .. }
        | Verdict::RuntimeError {
            test: Some(test), ..
        } => *test,
        Verdict::Accepted { .. }
        | Verdict::RuntimeError { test: None, .. }
        | Verdict::CompileError { .. }
        | Verdict::TimeLimit
        | Verdict::MemoryLimit
        | Verdict::JudgeError { .. } => return None,
    };
    let case = problem.tests.get(usize::try_from(test).ok()?)?;
    Some(FailingTest {
        args: case.args.clone(),
        expected: case.expected.clone(),
    })
}

pub(crate) const fn kind(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Accepted { .. } => "accepted",
        Verdict::WrongAnswer { .. } => "wrong_answer",
        Verdict::CompileError { .. } => "compile_error",
        Verdict::RuntimeError { .. } => "runtime_error",
        Verdict::TimeLimit => "time_limit",
        Verdict::MemoryLimit => "memory_limit",
        Verdict::JudgeError { .. } => "judge_error",
    }
}
