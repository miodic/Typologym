use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::num::NonZeroU32;
use core::str::FromStr;
use core::time::Duration;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use achievements::{TextCounts, category_slot, earned_text, text_achievements};
use api::{
    AchievementId, AchievementState, Category, Counts, DomainId, Lang, LeaderboardEntry, Mark,
    ParagraphIdx, PassageId, Player, PlayerId, PlayerName, Qid, Revision, TopicId,
};
use rusqlite::types::Type;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};
use typing::Score;

use crate::Error;
use crate::attempt::ValidAttempt;

mod code;

pub(crate) use code::{CodeBests, Run};

const MIGRATIONS: [&str; 3] = [
    "
    CREATE TABLE players (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        lang TEXT NOT NULL,
        created_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE attempts (
        id INTEGER PRIMARY KEY,
        player_id INTEGER NOT NULL REFERENCES players(id),
        qid INTEGER NOT NULL,
        lang TEXT NOT NULL,
        category TEXT NOT NULL,
        revision INTEGER NOT NULL,
        typed INTEGER NOT NULL,
        errors INTEGER NOT NULL,
        elapsed_ms INTEGER NOT NULL,
        wpm REAL NOT NULL,
        accuracy REAL NOT NULL,
        completed INTEGER NOT NULL,
        start_paragraph INTEGER NOT NULL,
        end_paragraph INTEGER NOT NULL,
        ended_ms INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX attempts_player ON attempts(player_id, ended_ms);
    CREATE INDEX attempts_passage ON attempts(qid, lang, category, revision);
",
    "
    ALTER TABLE attempts ADD COLUMN domain TEXT NOT NULL DEFAULT 'wikipedia';
    DROP INDEX attempts_passage;
    CREATE INDEX attempts_passage ON attempts(domain, qid, lang, category, revision);
    ALTER TABLE players ADD COLUMN challenge_id INTEGER REFERENCES players(id) ON DELETE SET NULL;
    CREATE TABLE achievements (
        player_id INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
        id TEXT NOT NULL,
        earned_ms INTEGER NOT NULL,
        PRIMARY KEY (player_id, id)
    ) STRICT;
",
    "
    CREATE TABLE code_runs (
        id INTEGER PRIMARY KEY,
        player_id INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
        domain TEXT NOT NULL,
        problem TEXT NOT NULL,
        verdict TEXT NOT NULL,
        elapsed_ms INTEGER NOT NULL,
        first_submission INTEGER NOT NULL,
        created_ms INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX code_runs_player ON code_runs(player_id, domain, problem);
    CREATE TABLE code_solves (
        id INTEGER PRIMARY KEY,
        player_id INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
        domain TEXT NOT NULL,
        problem TEXT NOT NULL,
        elapsed_ms INTEGER NOT NULL,
        instructions INTEGER NOT NULL,
        first_try INTEGER NOT NULL,
        solved_ms INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX code_solves_player ON code_solves(player_id, domain, problem);
",
];

#[derive(Debug, Clone)]
pub struct Store {
    connection: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Recorded {
    pub(crate) personal_best: bool,
    pub(crate) previous_best_wpm: Option<f64>,
    pub(crate) earned: Vec<AchievementId>,
    pub(crate) challenge_met: Option<bool>,
    pub(crate) challenge_mark: Option<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PassageBest {
    pub(crate) qid: Qid,
    pub(crate) lang: Lang,
    pub(crate) category: Category,
    pub(crate) revision: Revision,
    pub(crate) mark: Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Played {
    pub(crate) qid: Qid,
    pub(crate) lang: Lang,
    pub(crate) last_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChallengeChange {
    Set(Player),
    UnknownPlayer,
    UnknownChallenge,
    SelfChallenge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StoredAttempt {
    pub(crate) passage: PassageId,
    pub(crate) revision: Revision,
    pub(crate) counts: Counts,
    pub(crate) wpm: f64,
    pub(crate) accuracy: f64,
    pub(crate) completed: bool,
    pub(crate) start_paragraph: ParagraphIdx,
    pub(crate) end_paragraph: ParagraphIdx,
    pub(crate) ended_ms: i64,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let database = |source| Error::Database {
            path: path.into(),
            source,
        };
        let connection = Connection::open(path).map_err(database)?;
        let mode: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(database)?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::JournalMode {
                path: path.into(),
                mode,
            });
        }
        Self::init(connection, path)
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let path = Path::new(":memory:");
        let connection = Connection::open_in_memory().map_err(|source| Error::Database {
            path: path.into(),
            source,
        })?;
        Self::init(connection, path)
    }

    fn init(mut connection: Connection, path: &Path) -> Result<Self, Error> {
        let database = |source| Error::Database {
            path: path.into(),
            source,
        };
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(database)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let found: u32 = transaction
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(database)?;
        let known = u32::try_from(MIGRATIONS.len()).unwrap_or(u32::MAX);
        let pending = usize::try_from(found)
            .ok()
            .and_then(|found| MIGRATIONS.get(found..))
            .ok_or_else(|| Error::SchemaTooNew {
                path: path.into(),
                found,
                known,
            })?;
        for migration in pending {
            transaction.execute_batch(migration).map_err(database)?;
        }
        if !pending.is_empty() {
            transaction
                .pragma_update(None, "user_version", known)
                .map_err(database)?;
        }
        transaction.commit().map_err(database)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // Why: a panic inside the lock rolls back its open transaction so the connection stays consistent.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn players(&self) -> rusqlite::Result<Vec<Player>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT id, name, lang, challenge_id FROM players ORDER BY name_key, id",
        )?;
        statement.query_map([], player)?.collect()
    }

    pub(crate) fn player(&self, id: PlayerId) -> rusqlite::Result<Option<Player>> {
        self.lock()
            .query_row(
                "SELECT id, name, lang, challenge_id FROM players WHERE id = ?1",
                [id.get()],
                player,
            )
            .optional()
    }

    pub(crate) fn create_player(
        &self,
        name: PlayerName,
        now_ms: i64,
    ) -> rusqlite::Result<Option<Player>> {
        let lang = Lang::De;
        let connection = self.lock();
        let inserted = connection.execute(
            "INSERT INTO players (name, name_key, lang, created_ms) VALUES (?1, ?2, ?3, ?4)",
            params![name.as_str(), name.key(), lang.as_str(), now_ms],
        );
        match inserted {
            Ok(_) => Ok(Some(Player {
                id: PlayerId::from(connection.last_insert_rowid()),
                name,
                lang,
                challenge: None,
            })),
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn set_lang(&self, id: PlayerId, lang: Lang) -> rusqlite::Result<Option<Player>> {
        self.lock()
            .query_row(
                "UPDATE players SET lang = ?2 WHERE id = ?1
                 RETURNING id, name, lang, challenge_id",
                params![id.get(), lang.as_str()],
                player,
            )
            .optional()
    }

    pub(crate) fn set_challenge(
        &self,
        id: PlayerId,
        challenge: Option<PlayerId>,
    ) -> rusqlite::Result<ChallengeChange> {
        if challenge == Some(id) {
            return Ok(ChallengeChange::SelfChallenge);
        }
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(challenge) = challenge {
            let known = transaction
                .query_row(
                    "SELECT 1 FROM players WHERE id = ?1",
                    [challenge.get()],
                    |_| Ok(()),
                )
                .optional()?;
            if known.is_none() {
                return Ok(ChallengeChange::UnknownChallenge);
            }
        }
        let updated = transaction
            .query_row(
                "UPDATE players SET challenge_id = ?2 WHERE id = ?1
                 RETURNING id, name, lang, challenge_id",
                params![id.get(), challenge.map(PlayerId::get)],
                player,
            )
            .optional()?;
        transaction.commit()?;
        Ok(updated.map_or(ChallengeChange::UnknownPlayer, ChallengeChange::Set))
    }

    pub(crate) fn record(
        &self,
        attempt: &ValidAttempt,
        ended_ms: i64,
        topic_of: impl Fn(DomainId, Qid) -> Option<TopicId>,
    ) -> rusqlite::Result<Option<Recorded>> {
        let id = attempt.passage();
        let revision = sql_revision(attempt.revision())?;
        let player_id = attempt.player().get();
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(challenge) = transaction
            .query_row(
                "SELECT challenge_id FROM players WHERE id = ?1",
                [player_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let (previous_best, challenge_best) = if attempt.counts_for_best() {
            let challenge_best = match challenge {
                Some(challenge) => best_of(&transaction, challenge, id, revision)?,
                None => None,
            };
            (
                best_of(&transaction, player_id, id, revision)?,
                challenge_best,
            )
        } else {
            (None, None)
        };
        transaction.execute(
            "INSERT INTO attempts (player_id, domain, qid, lang, category, revision, typed, errors,
                 elapsed_ms, wpm, accuracy, completed, start_paragraph, end_paragraph, ended_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                player_id,
                id.domain.as_str(),
                id.qid.get().get(),
                id.lang.as_str(),
                id.category.as_str(),
                revision,
                attempt.typed(),
                attempt.errors(),
                attempt.elapsed_ms(),
                attempt.wpm(),
                attempt.accuracy(),
                attempt.completed(),
                attempt.start_paragraph().get(),
                attempt.end_paragraph().get(),
                ended_ms,
            ],
        )?;
        let score = attempt.score();
        let personal_best =
            attempt.counts_for_best() && previous_best.is_none_or(|(best, _)| score > best);
        let challenge_met = challenge_best.map(|(best, _)| score >= best);
        let challenge_mark = challenge_best.map(|(_, mark)| mark);
        let mut counts = text_counts(&transaction, attempt.player(), topic_of)?;
        counts.improved = personal_best && previous_best.is_some();
        counts.challenge_met = challenge_met == Some(true);
        let earned = grant(
            &transaction,
            attempt.player(),
            earned_text(&counts),
            ended_ms,
        )?;
        transaction.commit()?;
        Ok(Some(Recorded {
            personal_best,
            previous_best_wpm: previous_best.map(|(_, mark)| mark.wpm),
            earned,
            challenge_met,
            challenge_mark,
        }))
    }

    pub(crate) fn attempts(&self, player: PlayerId) -> rusqlite::Result<Vec<StoredAttempt>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT domain, qid, lang, category, revision, typed, errors, elapsed_ms, wpm,
                 accuracy, completed, start_paragraph, end_paragraph, ended_ms
             FROM attempts WHERE player_id = ?1 ORDER BY ended_ms DESC, id DESC",
        )?;
        statement
            .query_map([player.get()], stored_attempt)?
            .collect()
    }

    pub(crate) fn passage_bests(
        &self,
        player: PlayerId,
        domain: DomainId,
    ) -> rusqlite::Result<Vec<PassageBest>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT qid, lang, category, revision, wpm, accuracy FROM (
                 SELECT qid, lang, category, revision, wpm, accuracy, ROW_NUMBER() OVER (
                     PARTITION BY qid, lang, category, revision
                     ORDER BY accuracy DESC, wpm DESC
                 ) AS rank
                 FROM attempts
                 WHERE player_id = ?1 AND domain = ?2 AND completed = 1
                   AND category != 'marathon'
             )
             WHERE rank = 1",
        )?;
        statement
            .query_map(params![player.get(), domain.as_str()], |row| {
                let qid: NonZeroU32 = row.get(0)?;
                Ok(PassageBest {
                    qid: Qid::from(qid),
                    lang: parsed(row, 1)?,
                    category: parsed(row, 2)?,
                    revision: Revision::from(row.get::<_, u64>(3)?),
                    mark: Mark {
                        wpm: row.get(4)?,
                        accuracy: row.get(5)?,
                    },
                })
            })?
            .collect()
    }

    pub(crate) fn played(
        &self,
        player: PlayerId,
        domain: DomainId,
    ) -> rusqlite::Result<Vec<Played>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT qid, lang, MAX(ended_ms) FROM attempts
             WHERE player_id = ?1 AND domain = ?2
             GROUP BY qid, lang",
        )?;
        statement
            .query_map(params![player.get(), domain.as_str()], |row| {
                let qid: NonZeroU32 = row.get(0)?;
                Ok(Played {
                    qid: Qid::from(qid),
                    lang: parsed(row, 1)?,
                    last_ms: row.get(2)?,
                })
            })?
            .collect()
    }

    pub(crate) fn text_achievements(
        &self,
        player: PlayerId,
    ) -> rusqlite::Result<Vec<AchievementState>> {
        let earned = self.earned(player)?;
        Ok(text_achievements()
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

    pub(crate) fn earned(
        &self,
        player: PlayerId,
    ) -> rusqlite::Result<BTreeMap<AchievementId, i64>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare_cached("SELECT id, earned_ms FROM achievements WHERE player_id = ?1")?;
        statement
            .query_map([player.get()], |row| {
                Ok((AchievementId::from(row.get::<_, String>(0)?), row.get(1)?))
            })?
            .collect()
    }

    pub(crate) fn leaderboard(
        &self,
        id: PassageId,
        revision: Revision,
    ) -> rusqlite::Result<Vec<LeaderboardEntry>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT name, wpm, accuracy, ended_ms FROM (
                 SELECT p.name, a.wpm, a.accuracy, a.ended_ms, ROW_NUMBER() OVER (
                     PARTITION BY a.player_id
                     ORDER BY a.accuracy DESC, a.wpm DESC, a.ended_ms ASC
                 ) AS player_rank
                 FROM attempts a JOIN players p ON p.id = a.player_id
                 WHERE a.domain = ?1 AND a.qid = ?2 AND a.lang = ?3 AND a.category = ?4
                   AND a.revision = ?5 AND a.completed = 1
             )
             WHERE player_rank = 1
             ORDER BY accuracy DESC, wpm DESC, ended_ms ASC
             LIMIT 10",
        )?;
        let rows = statement.query_map(
            params![
                id.domain.as_str(),
                id.qid.get().get(),
                id.lang.as_str(),
                id.category.as_str(),
                sql_revision(revision)?
            ],
            |row| {
                let name: String = row.get(0)?;
                Ok(LeaderboardEntry {
                    name: PlayerName::try_from(name).map_err(|error| conversion(0, error))?,
                    wpm: row.get(1)?,
                    accuracy: row.get(2)?,
                    ended_ms: row.get(3)?,
                })
            },
        )?;
        rows.collect()
    }
}

fn best_of(
    connection: &Connection,
    player_id: i64,
    id: PassageId,
    revision: i64,
) -> rusqlite::Result<Option<(Score, Mark)>> {
    connection
        .query_row(
            "SELECT typed, errors, elapsed_ms, wpm, accuracy FROM attempts
             WHERE player_id = ?1 AND domain = ?2 AND qid = ?3 AND lang = ?4 AND category = ?5
               AND revision = ?6 AND completed = 1
             ORDER BY accuracy DESC, wpm DESC
             LIMIT 1",
            params![
                player_id,
                id.domain.as_str(),
                id.qid.get().get(),
                id.lang.as_str(),
                id.category.as_str(),
                revision
            ],
            |row| {
                let counts = Counts {
                    typed: row.get(0)?,
                    errors: row.get(1)?,
                    elapsed: Duration::from_millis(row.get(2)?),
                };
                let mark = Mark {
                    wpm: row.get(3)?,
                    accuracy: row.get(4)?,
                };
                Ok((Score::of(&counts), mark))
            },
        )
        .optional()
}

pub(crate) fn text_counts(
    connection: &Connection,
    player: PlayerId,
    topic_of: impl Fn(DomainId, Qid) -> Option<TopicId>,
) -> rusqlite::Result<TextCounts> {
    let mut counts = connection.query_row(
        "SELECT
             COALESCE(SUM(completed), 0),
             COALESCE(SUM(completed AND category = 'short'), 0),
             COALESCE(SUM(completed AND category = 'medium'), 0),
             COALESCE(SUM(completed AND category = 'long'), 0),
             COALESCE(SUM(completed AND category = 'marathon'), 0),
             COALESCE(MAX(CASE WHEN completed AND category != 'marathon' THEN wpm END), 0.0),
             COALESCE(MAX(completed AND category = 'short' AND errors = 0), 0),
             COALESCE(MAX(completed AND category = 'medium' AND errors = 0), 0),
             COALESCE(MAX(completed AND category = 'long' AND errors = 0), 0),
             COALESCE(SUM(completed AND typed * 100 >= (typed + errors) * 99), 0),
             COALESCE(SUM(typed), 0),
             COALESCE(SUM(elapsed_ms), 0),
             COUNT(DISTINCT CASE WHEN completed THEN domain END),
             COUNT(DISTINCT CASE WHEN completed THEN lang END)
         FROM attempts WHERE player_id = ?1",
        [player.get()],
        |row| {
            let mut counts = TextCounts {
                completed: row.get(0)?,
                best_wpm_non_marathon: row.get(5)?,
                completed_at_99: row.get(9)?,
                chars_typed: row.get(10)?,
                time_typed_ms: row.get(11)?,
                domains: row.get(12)?,
                languages: row.get(13)?,
                ..TextCounts::default()
            };
            for category in Category::ALL {
                let slot = category_slot(category);
                if let Some(count) = counts.completed_by_category.get_mut(slot) {
                    *count = row.get(1 + slot)?;
                }
                if let Some(flawless) = counts.flawless.get_mut(slot) {
                    *flawless = row.get(6 + slot)?;
                }
            }
            Ok(counts)
        },
    )?;
    let mut statement = connection.prepare_cached(
        "SELECT DISTINCT domain, qid FROM attempts WHERE player_id = ?1 AND completed = 1",
    )?;
    let articles = statement
        .query_map([player.get()], |row| {
            let qid: NonZeroU32 = row.get(1)?;
            Ok((parsed::<DomainId>(row, 0)?, Qid::from(qid)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let topics: BTreeSet<(DomainId, TopicId)> = articles
        .iter()
        .filter_map(|&(domain, qid)| Some((domain, topic_of(domain, qid)?)))
        .collect();
    counts.articles = u32::try_from(articles.len()).unwrap_or(u32::MAX);
    counts.topics = u32::try_from(topics.len()).unwrap_or(u32::MAX);
    Ok(counts)
}

fn grant(
    connection: &Connection,
    player: PlayerId,
    ids: Vec<AchievementId>,
    now_ms: i64,
) -> rusqlite::Result<Vec<AchievementId>> {
    let mut statement = connection.prepare_cached(
        "INSERT INTO achievements (player_id, id, earned_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT DO NOTHING",
    )?;
    let mut earned = Vec::new();
    for id in ids {
        if statement.execute(params![player.get(), id.as_str(), now_ms])? == 1 {
            earned.push(id);
        }
    }
    Ok(earned)
}

fn sql_revision(revision: Revision) -> rusqlite::Result<i64> {
    i64::try_from(revision.get())
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

fn player(row: &Row<'_>) -> rusqlite::Result<Player> {
    let name: String = row.get(1)?;
    Ok(Player {
        id: PlayerId::from(row.get::<_, i64>(0)?),
        name: PlayerName::try_from(name).map_err(|error| conversion(1, error))?,
        lang: parsed(row, 2)?,
        challenge: row.get::<_, Option<i64>>(3)?.map(PlayerId::from),
    })
}

fn stored_attempt(row: &Row<'_>) -> rusqlite::Result<StoredAttempt> {
    let qid: NonZeroU32 = row.get(1)?;
    let elapsed_ms: u64 = row.get(7)?;
    Ok(StoredAttempt {
        passage: PassageId {
            domain: parsed(row, 0)?,
            qid: Qid::from(qid),
            lang: parsed(row, 2)?,
            category: parsed::<Category>(row, 3)?,
        },
        revision: Revision::from(row.get::<_, u64>(4)?),
        counts: Counts {
            typed: row.get(5)?,
            errors: row.get(6)?,
            elapsed: Duration::from_millis(elapsed_ms),
        },
        wpm: row.get(8)?,
        accuracy: row.get(9)?,
        completed: row.get(10)?,
        start_paragraph: ParagraphIdx::from(row.get::<_, u32>(11)?),
        end_paragraph: ParagraphIdx::from(row.get::<_, u32>(12)?),
        ended_ms: row.get(13)?,
    })
}

fn parsed<T>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T>
where
    T: FromStr,
    T::Err: core::error::Error + Send + Sync + 'static,
{
    let text: String = row.get(idx)?;
    text.parse().map_err(|error| conversion(idx, error))
}

fn conversion(
    idx: usize,
    error: impl core::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_counts_match_a_hand_count() {
        let store = Store::open_in_memory().unwrap();
        let connection = store.lock();
        connection
            .execute_batch(
                "INSERT INTO players (id, name, name_key, lang, created_ms)
                 VALUES (1, 'A', 'a', 'de', 0), (2, 'B', 'b', 'de', 0);",
            )
            .unwrap();
        let rows = [
            (1, "wikipedia", 1, "de", "short", 300, 0, 60_000, 60.0, true),
            (
                1,
                "wikipedia",
                1,
                "en",
                "medium",
                1000,
                20,
                120_000,
                100.0,
                true,
            ),
            (
                1,
                "wikipedia",
                2,
                "en",
                "long",
                2000,
                10,
                300_000,
                80.0,
                true,
            ),
            (
                1,
                "wikipedia",
                3,
                "de",
                "marathon",
                5000,
                0,
                900_000,
                130.0,
                true,
            ),
            (
                1,
                "wikipedia",
                4,
                "de",
                "marathon",
                700,
                5,
                100_000,
                40.0,
                false,
            ),
            (1, "poetry", 1, "de", "short", 250, 1, 50_000, 61.5, true),
            (
                2,
                "wikipedia",
                5,
                "en",
                "short",
                9999,
                0,
                9_999,
                200.0,
                true,
            ),
        ];
        for (player, domain, qid, lang, category, typed, errors, elapsed_ms, wpm, completed) in rows
        {
            connection
                .execute(
                    "INSERT INTO attempts (player_id, domain, qid, lang, category, revision,
                         typed, errors, elapsed_ms, wpm, accuracy, completed, start_paragraph,
                         end_paragraph, ended_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?8, ?9, 0.0, ?10, 0, 0, 0)",
                    params![
                        player, domain, qid, lang, category, typed, errors, elapsed_ms, wpm,
                        completed
                    ],
                )
                .unwrap();
        }
        let topic_of = |domain: DomainId, qid: Qid| -> Option<TopicId> {
            let topic = match (domain.as_str(), qid.get().get()) {
                ("wikipedia", 1 | 3) => "biology",
                ("wikipedia", 2) => "physics",
                ("wikipedia", 4) => "chemistry",
                ("poetry", 1) => "ballads",
                _ => return None,
            };
            Some(TopicId::try_from(topic).unwrap())
        };
        let counts = text_counts(&connection, PlayerId::from(1), topic_of).unwrap();
        assert_eq!(
            counts,
            TextCounts {
                completed: 5,
                completed_by_category: [2, 1, 1, 1],
                best_wpm_non_marathon: 100.0,
                flawless: [true, false, false],
                completed_at_99: 4,
                chars_typed: 9250,
                time_typed_ms: 1_530_000,
                topics: 3,
                articles: 4,
                domains: 2,
                languages: 2,
                improved: false,
                challenge_met: false,
            }
        );
        let empty = text_counts(&connection, PlayerId::from(3), topic_of).unwrap();
        assert_eq!(empty, TextCounts::default());
    }
}
