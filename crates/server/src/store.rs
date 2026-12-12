use alloc::sync::Arc;
use core::num::NonZeroU32;
use core::str::FromStr;
use core::time::Duration;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use api::{
    Category, Counts, DomainId, Lang, LeaderboardEntry, ParagraphIdx, PassageId, Player, PlayerId,
    PlayerName, Qid, Revision,
};
use rusqlite::types::Type;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};
use typing::Score;

use crate::Error;
use crate::attempt::ValidAttempt;

const MIGRATIONS: [&str; 1] = ["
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
"];

const STORED_DOMAIN: &str = "wikipedia";

pub(crate) fn stored_domain() -> DomainId {
    DomainId::try_from(STORED_DOMAIN).expect("`wikipedia` is a valid domain id")
}

#[derive(Debug, Clone)]
pub struct Store {
    connection: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Recorded {
    pub(crate) personal_best: bool,
    pub(crate) previous_best_wpm: Option<f64>,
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
        let mut statement = connection
            .prepare_cached("SELECT id, name, lang FROM players ORDER BY name_key, id")?;
        statement.query_map([], player)?.collect()
    }

    pub(crate) fn player(&self, id: PlayerId) -> rusqlite::Result<Option<Player>> {
        self.lock()
            .query_row(
                "SELECT id, name, lang FROM players WHERE id = ?1",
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
                "UPDATE players SET lang = ?2 WHERE id = ?1 RETURNING id, name, lang",
                params![id.get(), lang.as_str()],
                player,
            )
            .optional()
    }

    pub(crate) fn record(
        &self,
        attempt: &ValidAttempt,
        ended_ms: i64,
    ) -> rusqlite::Result<Option<Recorded>> {
        let id = attempt.passage();
        let revision = sql_revision(attempt.revision())?;
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known = transaction
            .query_row(
                "SELECT 1 FROM players WHERE id = ?1",
                [attempt.player().get()],
                |_| Ok(()),
            )
            .optional()?;
        if known.is_none() {
            return Ok(None);
        }
        let previous_best: Option<(Score, f64)> = if attempt.counts_for_best() {
            transaction
                .query_row(
                    "SELECT typed, errors, elapsed_ms, wpm FROM attempts
                     WHERE player_id = ?1 AND qid = ?2 AND lang = ?3 AND category = ?4
                       AND revision = ?5 AND completed = 1
                     ORDER BY accuracy DESC, wpm DESC
                     LIMIT 1",
                    params![
                        attempt.player().get(),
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
                        Ok((Score::of(&counts), row.get(3)?))
                    },
                )
                .optional()?
        } else {
            None
        };
        transaction.execute(
            "INSERT INTO attempts (player_id, qid, lang, category, revision, typed, errors,
                 elapsed_ms, wpm, accuracy, completed, start_paragraph, end_paragraph, ended_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                attempt.player().get(),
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
        transaction.commit()?;
        let personal_best = attempt.counts_for_best()
            && previous_best.is_none_or(|(best, _)| attempt.score() > best);
        Ok(Some(Recorded {
            personal_best,
            previous_best_wpm: previous_best.map(|(_, wpm)| wpm),
        }))
    }

    pub(crate) fn attempts(&self, player: PlayerId) -> rusqlite::Result<Vec<StoredAttempt>> {
        let connection = self.lock();
        let mut statement = connection.prepare_cached(
            "SELECT qid, lang, category, revision, typed, errors, elapsed_ms, wpm, accuracy,
                 completed, start_paragraph, end_paragraph, ended_ms
             FROM attempts WHERE player_id = ?1 ORDER BY ended_ms DESC, id DESC",
        )?;
        statement
            .query_map([player.get()], stored_attempt)?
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
                 WHERE a.qid = ?1 AND a.lang = ?2 AND a.category = ?3 AND a.revision = ?4
                   AND a.completed = 1
             )
             WHERE player_rank = 1
             ORDER BY accuracy DESC, wpm DESC, ended_ms ASC
             LIMIT 10",
        )?;
        let rows = statement.query_map(
            params![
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
    })
}

fn stored_attempt(row: &Row<'_>) -> rusqlite::Result<StoredAttempt> {
    let qid: NonZeroU32 = row.get(0)?;
    let elapsed_ms: u64 = row.get(6)?;
    Ok(StoredAttempt {
        passage: PassageId {
            domain: stored_domain(),
            qid: Qid::from(qid),
            lang: parsed(row, 1)?,
            category: parsed::<Category>(row, 2)?,
        },
        revision: Revision::from(row.get::<_, u64>(3)?),
        counts: Counts {
            typed: row.get(4)?,
            errors: row.get(5)?,
            elapsed: Duration::from_millis(elapsed_ms),
        },
        wpm: row.get(7)?,
        accuracy: row.get(8)?,
        completed: row.get(9)?,
        start_paragraph: ParagraphIdx::from(row.get::<_, u32>(10)?),
        end_paragraph: ParagraphIdx::from(row.get::<_, u32>(11)?),
        ended_ms: row.get(12)?,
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
