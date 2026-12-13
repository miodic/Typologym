use alloc::collections::BTreeMap;

use achievements::{CodeCounts, code_achievements, earned_code};
use api::{
    AchievementId, AchievementState, CodeBest, CodeDomainId, PlayerId, ProblemId, VerdictKind,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::{Store, grant, parsed};
use crate::ProblemSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run<'a> {
    pub(crate) player: PlayerId,
    pub(crate) domain: &'a CodeDomainId,
    pub(crate) problem: &'a ProblemId,
    pub(crate) verdict: VerdictKind,
    pub(crate) elapsed_ms: u64,
    pub(crate) instructions: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeRecorded {
    pub(crate) previous: Option<CodeBest>,
    pub(crate) earned: Vec<AchievementId>,
}

pub(crate) type CodeBests = BTreeMap<(CodeDomainId, ProblemId), CodeBest>;

impl Store {
    pub(crate) fn record_run(
        &self,
        run: &Run<'_>,
        now_ms: i64,
        problems: &ProblemSet,
    ) -> rusqlite::Result<Option<CodeRecorded>> {
        let player = run.player.get();
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known = transaction
            .query_row("SELECT 1 FROM players WHERE id = ?1", [player], |_| Ok(()))
            .optional()?;
        if known.is_none() {
            return Ok(None);
        }
        let previous = best_of(&transaction, run.player, run.domain, run.problem)?;
        let first_submission = first_since_solve(&transaction, run)?;
        transaction.execute(
            "INSERT INTO code_runs (player_id, domain, problem, verdict, elapsed_ms,
                 first_submission, created_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                player,
                run.domain.as_str(),
                run.problem.as_str(),
                run.verdict.as_str(),
                run.elapsed_ms,
                first_submission,
                now_ms
            ],
        )?;
        let mut earned = Vec::new();
        if let Some(instructions) = run.instructions {
            transaction.execute(
                "INSERT INTO code_solves (player_id, domain, problem, elapsed_ms, instructions,
                     first_try, solved_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    player,
                    run.domain.as_str(),
                    run.problem.as_str(),
                    run.elapsed_ms,
                    instructions,
                    first_submission,
                    now_ms
                ],
            )?;
            let counts = code_counts(&transaction, run.player, problems)?;
            let ids = earned_code(&problems.refs(), &counts);
            earned = grant(&transaction, run.player, ids, now_ms)?;
        }
        transaction.commit()?;
        Ok(Some(CodeRecorded { previous, earned }))
    }

    pub(crate) fn code_bests(&self, player: PlayerId) -> rusqlite::Result<CodeBests> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT domain, problem, MIN(elapsed_ms), MIN(instructions) FROM code_solves
             WHERE player_id = ?1 GROUP BY domain, problem",
        )?;
        statement
            .query_map([player.get()], |row| {
                Ok((
                    (parsed(row, 0)?, parsed(row, 1)?),
                    CodeBest {
                        time_ms: row.get(2)?,
                        instructions: row.get(3)?,
                    },
                ))
            })?
            .collect()
    }

    pub(crate) fn code_achievements(
        &self,
        player: PlayerId,
        problems: &ProblemSet,
    ) -> rusqlite::Result<Vec<AchievementState>> {
        let earned = self.earned(player)?;
        Ok(code_achievements(&problems.refs(), &problems.names())
            .into_iter()
            .map(|achievement| {
                let earned_ms = earned.get(&achievement.id).copied();
                AchievementState {
                    achievement,
                    earned_ms,
                }
            })
            .collect())
    }
}

fn first_since_solve(connection: &Connection, run: &Run<'_>) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT NOT EXISTS (
             SELECT 1 FROM code_runs
             WHERE player_id = ?1 AND domain = ?2 AND problem = ?3
               AND id > COALESCE(
                   (SELECT MAX(id) FROM code_runs
                    WHERE player_id = ?1 AND domain = ?2 AND problem = ?3 AND verdict = ?4),
                   0)
         )",
        params![
            run.player.get(),
            run.domain.as_str(),
            run.problem.as_str(),
            VerdictKind::Accepted.as_str()
        ],
        |row| row.get(0),
    )
}

fn best_of(
    connection: &Connection,
    player: PlayerId,
    domain: &CodeDomainId,
    problem: &ProblemId,
) -> rusqlite::Result<Option<CodeBest>> {
    connection.query_row(
        "SELECT MIN(elapsed_ms), MIN(instructions) FROM code_solves
         WHERE player_id = ?1 AND domain = ?2 AND problem = ?3",
        params![player.get(), domain.as_str(), problem.as_str()],
        |row| {
            let time_ms: Option<u64> = row.get(0)?;
            let instructions: Option<u64> = row.get(1)?;
            Ok(time_ms
                .zip(instructions)
                .map(|(time_ms, instructions)| CodeBest {
                    time_ms,
                    instructions,
                }))
        },
    )
}

pub(crate) fn code_counts(
    connection: &Connection,
    player: PlayerId,
    problems: &ProblemSet,
) -> rusqlite::Result<CodeCounts> {
    let mut statement = connection.prepare_cached(
        "SELECT domain, problem, MIN(instructions), MAX(first_try) FROM code_solves
         WHERE player_id = ?1 GROUP BY domain, problem",
    )?;
    let rows = statement.query_map([player.get()], |row| {
        Ok((
            parsed::<CodeDomainId>(row, 0)?,
            parsed::<ProblemId>(row, 1)?,
            row.get::<_, u64>(2)?,
            row.get::<_, bool>(3)?,
        ))
    })?;
    let mut counts = CodeCounts::default();
    for row in rows {
        let (domain, problem, instructions, first_try) = row?;
        let efficient = problems
            .problem(&domain, &problem)
            .is_some_and(|known| instructions <= known.target_instructions);
        if first_try {
            counts.first_try = counts.first_try.saturating_add(1);
        }
        if efficient {
            counts.efficient.insert((domain.clone(), problem.clone()));
        }
        counts.solved.insert((domain, problem));
    }
    Ok(counts)
}
