use alloc::sync::Arc;
use core::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use achievements::text_achievements;
use api::{
    AchievementState, ArticleSummary, Attempt, AttemptResult, Category, ChallengeRequest,
    CodeDomainId, CodeDomainSummary, CodeProfile, CodeSolve, Domain, DomainId, DomainLibrary,
    ErrorCode, JudgeStatus, Lang, LeaderboardEntry, MAX_ELAPSED_MS, NewAttempt, NewPlayer,
    ParagraphIdx, PassageId, PassageResponse, Player, PlayerId, PlayerName, ProblemId, ProblemView,
    Profile, Resume, SetLang, Submission, SubmissionResult, Verdict,
};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use tower_http::services::{ServeDir, ServeFile};

use crate::attempt::ValidAttempt;
use crate::code;
use crate::library::{self, Marks};
use crate::store::ChallengeChange;
use crate::store::{CodeBests, Run};
use crate::{AppState, ProblemSet, stats};

pub fn router(state: AppState) -> Router {
    let site =
        ServeDir::new(&*state.site_dir).fallback(ServeFile::new(state.site_dir.join("index.html")));
    let api = Router::new()
        .route("/players", get(players).post(create_player))
        .route("/players/{id}/lang", put(set_lang))
        .route("/players/{id}/challenge", put(set_challenge))
        .route("/players/{id}/stats", get(player_stats))
        .route("/players/{id}/resume", get(player_resume))
        .route("/players/{id}/achievements", get(player_achievements))
        .route("/players/{id}/code", get(player_code))
        .route("/code/domains", get(code_domains))
        .route("/code/problems/{domain}/{problem}", get(code_problem))
        .route("/code/submissions", post(submit))
        .route("/code/status", get(judge_status))
        .route("/domains", get(domains))
        .route("/domains/{domain}/library", get(domain_library))
        .route("/articles", get(articles))
        .route("/passages/{domain}/{qid}/{lang}/{category}", get(passage))
        .route("/attempts", post(record))
        .route(
            "/leaderboard/{domain}/{qid}/{lang}/{category}",
            get(leaderboard),
        )
        .fallback(unknown_route);
    Router::new()
        .nest("/api", api)
        .fallback_service(site)
        .with_state(state)
}

#[derive(Debug)]
struct ApiError(api::Error);

type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self(api::Error {
            code,
            detail: detail.into(),
        })
    }

    fn not_found(detail: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, detail)
    }

    fn invalid_attempt(detail: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidAttempt, detail)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0.code {
            ErrorCode::InvalidName
            | ErrorCode::InvalidAttempt
            | ErrorCode::InvalidChallenge
            | ErrorCode::InvalidSubmission => StatusCode::BAD_REQUEST,
            ErrorCode::NameTaken => StatusCode::CONFLICT,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(self.0)).into_response()
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new(ErrorCode::Internal, format!("the database failed: {error}"))
    }
}

impl From<crate::Error> for ApiError {
    fn from(error: crate::Error) -> Self {
        let mut detail = error.to_string();
        let mut source = core::error::Error::source(&error);
        while let Some(cause) = source {
            let _ = write!(detail, ": {cause}");
            source = cause.source();
        }
        Self::new(ErrorCode::Internal, detail)
    }
}

async fn blocking<T, F>(work: F) -> ApiResult<T>
where
    F: FnOnce() -> ApiResult<T> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        ApiError::new(
            ErrorCode::Internal,
            format!("a blocking task failed: {error}"),
        )
    })?
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn player_id(id: &str) -> ApiResult<PlayerId> {
    id.parse()
        .map_err(|error: api::InvalidValue| ApiError::not_found(error.to_string()))
}

type PassagePath = (String, String, String, String);

fn passage_id((domain, qid, lang, category): &PassagePath) -> ApiResult<PassageId> {
    let not_found = |error: api::InvalidValue| ApiError::not_found(error.to_string());
    Ok(PassageId {
        domain: domain.parse().map_err(not_found)?,
        qid: qid.parse().map_err(not_found)?,
        lang: lang.parse().map_err(not_found)?,
        category: category.parse().map_err(not_found)?,
    })
}

async fn unknown_route(uri: Uri) -> ApiError {
    ApiError::not_found(format!("no API route matches {uri}"))
}

async fn players(State(state): State<AppState>) -> ApiResult<Json<Vec<Player>>> {
    blocking(move || Ok(Json(state.store.players()?))).await
}

async fn create_player(
    State(state): State<AppState>,
    body: Result<Json<NewPlayer>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Player>)> {
    let invalid = |detail: String| ApiError::new(ErrorCode::InvalidName, detail);
    let Json(body) = body.map_err(|error| invalid(error.body_text()))?;
    let name = PlayerName::try_from(body.name).map_err(|error| invalid(error.to_string()))?;
    blocking(move || {
        let taken = format!("the name `{name}` is taken");
        let player = state
            .store
            .create_player(name, now_ms())?
            .ok_or_else(|| ApiError::new(ErrorCode::NameTaken, taken))?;
        Ok((StatusCode::CREATED, Json(player)))
    })
    .await
}

async fn set_lang(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<SetLang>, JsonRejection>,
) -> ApiResult<Json<Player>> {
    let id = player_id(&id)?;
    let Json(SetLang { lang }) = body.map_err(|error| ApiError::not_found(error.body_text()))?;
    blocking(move || {
        let player = state
            .store
            .set_lang(id, lang)?
            .ok_or_else(|| ApiError::not_found(format!("no player has the id {id}")))?;
        Ok(Json(player))
    })
    .await
}

fn unknown_player(id: PlayerId) -> ApiError {
    ApiError::not_found(format!("no player has the id {id}"))
}

fn parsed<T: core::str::FromStr<Err = api::InvalidValue>>(text: &str) -> ApiResult<T> {
    text.parse()
        .map_err(|error: api::InvalidValue| ApiError::not_found(error.to_string()))
}

async fn set_challenge(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<ChallengeRequest>, JsonRejection>,
) -> ApiResult<Json<Player>> {
    let id = player_id(&id)?;
    let invalid = |detail: String| ApiError::new(ErrorCode::InvalidChallenge, detail);
    let Json(ChallengeRequest { challenge }) = body.map_err(|error| invalid(error.body_text()))?;
    blocking(move || match state.store.set_challenge(id, challenge)? {
        ChallengeChange::Set(player) => Ok(Json(player)),
        ChallengeChange::UnknownPlayer => Err(unknown_player(id)),
        ChallengeChange::UnknownChallenge => Err(ApiError::not_found(format!(
            "no player has the id {}, so player {id} cannot challenge them",
            challenge.map_or(0, PlayerId::get)
        ))),
        ChallengeChange::SelfChallenge => Err(invalid(format!(
            "player {id} cannot challenge themself; choose another player"
        ))),
    })
    .await
}

async fn player_stats(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Profile>> {
    let id = player_id(&id)?;
    blocking(move || {
        let player = state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
        let attempts = state.store.attempts(id)?;
        Ok(Json(stats::profile(&player, &attempts, &state.corpus)))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct ResumeQuery {
    lang: String,
    domain: Option<String>,
}

async fn player_resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<ResumeQuery>, QueryRejection>,
) -> ApiResult<Json<Vec<Resume>>> {
    let id = player_id(&id)?;
    let Query(query) = query.map_err(|err| ApiError::not_found(err.body_text()))?;
    let lang: Lang = parsed(&query.lang)?;
    let domain: Option<DomainId> = query.domain.as_deref().map(parsed).transpose()?;
    blocking(move || {
        state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
        let attempts = state.store.attempts(id)?;
        Ok(Json(stats::resume(&attempts, domain, lang, &state.corpus)))
    })
    .await
}

async fn player_achievements(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<AchievementState>>> {
    let id = player_id(&id)?;
    blocking(move || {
        state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
        Ok(Json(state.store.text_achievements(id)?))
    })
    .await
}

async fn domains(State(state): State<AppState>) -> Json<Vec<Domain>> {
    Json(state.corpus.domains().to_vec())
}

#[derive(Debug, Deserialize)]
struct LibraryQuery {
    player: Option<String>,
    lang: Option<String>,
}

async fn domain_library(
    State(state): State<AppState>,
    Path(domain): Path<String>,
    query: Result<Query<LibraryQuery>, QueryRejection>,
) -> ApiResult<Json<DomainLibrary>> {
    let domain: DomainId = parsed(&domain)?;
    let Query(query) = query.map_err(|err| ApiError::not_found(err.body_text()))?;
    let lang: Option<Lang> = query.lang.as_deref().map(parsed).transpose()?;
    let player = query.player.as_deref().map(player_id).transpose()?;
    if state.corpus.domain(domain).is_none() {
        return Err(unknown_domain(domain));
    }
    blocking(move || {
        let (mine, challenge, played, challenge_id) = match player {
            Some(id) => {
                let player = state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
                let challenge = match player.challenge {
                    Some(challenge) => state.store.passage_bests(challenge, domain)?,
                    None => Vec::new(),
                };
                (
                    state.store.passage_bests(id, domain)?,
                    challenge,
                    state.store.played(id, domain)?,
                    player.challenge,
                )
            }
            None => (Vec::new(), Vec::new(), Vec::new(), None),
        };
        let manifest = state
            .corpus
            .domain(domain)
            .ok_or_else(|| unknown_domain(domain))?;
        let marks = Marks {
            mine: &mine,
            challenge: &challenge,
            played: &played,
        };
        let library = library::build(&state.corpus, manifest, lang, challenge_id, marks);
        Ok(Json(library))
    })
    .await
}

fn unknown_domain(domain: DomainId) -> ApiError {
    ApiError::not_found(format!("the corpus holds no domain `{domain}`"))
}

#[derive(Debug, Deserialize)]
struct ArticlesQuery {
    lang: Option<String>,
}

async fn articles(
    State(state): State<AppState>,
    query: Result<Query<ArticlesQuery>, QueryRejection>,
) -> ApiResult<Json<Vec<ArticleSummary>>> {
    let Query(query) = query.map_err(|error| ApiError::not_found(error.body_text()))?;
    let lang = query
        .lang
        .map(|lang| lang.parse::<Lang>())
        .transpose()
        .map_err(|error| ApiError::not_found(error.to_string()))?;
    Ok(Json(state.corpus.summaries(lang)))
}

#[derive(Debug, Deserialize)]
struct PassageQuery {
    from: Option<String>,
}

async fn passage(
    State(state): State<AppState>,
    Path(parts): Path<PassagePath>,
    query: Result<Query<PassageQuery>, QueryRejection>,
) -> ApiResult<Json<PassageResponse>> {
    let id = passage_id(&parts)?;
    let Query(query) = query.map_err(|err| ApiError::not_found(err.body_text()))?;
    let from = match (query.from, id.category) {
        (None, _) => None,
        (Some(from), Category::Marathon) => Some(
            from.parse::<u32>()
                .map(ParagraphIdx::from)
                .map_err(|_| ApiError::not_found(format!("`{from}` is not a paragraph of {id}")))?,
        ),
        (Some(_), Category::Short | Category::Medium | Category::Long) => {
            return Err(ApiError::not_found(format!(
                "only a marathon starts at a paragraph, and {id} is not one"
            )));
        }
    };
    let not_offered = move || ApiError::not_found(format!("the corpus does not offer {id}"));
    let offered = state
        .corpus
        .get(id.domain, id.qid, id.lang)
        .is_some_and(|entry| entry.offers(id.category));
    if !offered {
        return Err(not_offered());
    }
    blocking(move || {
        let entry = state
            .corpus
            .get(id.domain, id.qid, id.lang)
            .ok_or_else(not_offered)?;
        let article = entry.read()?;
        let passage = match from {
            Some(from) => article.marathon_from(from).ok_or_else(|| {
                ApiError::not_found(format!(
                    "{id} has {} paragraphs, and paragraph {from} is past them",
                    article.paragraph_count()
                ))
            })?,
            None => article.passage(id.category).ok_or_else(not_offered)?,
        };
        let header = article.header;
        Ok(Json(PassageResponse {
            id,
            title: header.title,
            url: header.url,
            revision: header.revision,
            license: header.license,
            passage,
        }))
    })
    .await
}

async fn record(
    State(state): State<AppState>,
    body: Result<Json<NewAttempt>, JsonRejection>,
) -> ApiResult<Json<AttemptResult>> {
    let Json(new) = body.map_err(|error| ApiError::invalid_attempt(error.body_text()))?;
    let id = new.passage;
    blocking(move || {
        let entry = state
            .corpus
            .get(id.domain, id.qid, id.lang)
            .filter(|entry| entry.offers(id.category))
            .ok_or_else(|| ApiError::invalid_attempt(format!("the corpus does not offer {id}")))?;
        let article = entry.read()?;
        let valid = ValidAttempt::new(&new, &article).map_err(ApiError::invalid_attempt)?;
        let ended_ms = now_ms();
        let corpus = &state.corpus;
        let recorded = state
            .store
            .record(&valid, ended_ms, |domain, qid| corpus.topic_of(domain, qid))?
            .ok_or_else(|| {
                ApiError::invalid_attempt(format!("no player has the id {}", new.player))
            })?;
        for earned in &recorded.earned {
            eprintln!("achievement earned player={} id={earned}", new.player);
        }
        Ok(Json(AttemptResult {
            attempt: Attempt {
                passage: id,
                title: article.header.title,
                counts: new.counts,
                wpm: valid.wpm(),
                accuracy: valid.accuracy(),
                completed: valid.completed(),
                start_paragraph: valid.start_paragraph(),
                end_paragraph: valid.end_paragraph(),
                ended_ms,
            },
            personal_best: recorded.personal_best,
            previous_best_wpm: recorded.previous_best_wpm,
            earned: text_achievements()
                .into_iter()
                .filter(|achievement| recorded.earned.contains(&achievement.id))
                .collect(),
            challenge_met: recorded.challenge_met,
            challenge_mark: recorded.challenge_mark,
        }))
    })
    .await
}

async fn leaderboard(
    State(state): State<AppState>,
    Path(parts): Path<PassagePath>,
) -> ApiResult<Json<Vec<LeaderboardEntry>>> {
    let id = passage_id(&parts)?;
    let revision = state
        .corpus
        .get(id.domain, id.qid, id.lang)
        .filter(|entry| entry.offers(id.category))
        .map(|entry| entry.header().revision)
        .ok_or_else(|| ApiError::not_found(format!("the corpus does not offer {id}")))?;
    if id.category == Category::Marathon {
        return Ok(Json(Vec::new()));
    }
    blocking(move || Ok(Json(state.store.leaderboard(id, revision)?))).await
}

const MAX_CODE_BYTES: usize = 64 * 1024;

#[derive(Debug, Deserialize)]
struct PlayerQuery {
    player: Option<String>,
}

fn code_ids(domain: &str, problem: &str) -> ApiResult<(CodeDomainId, ProblemId)> {
    let not_found = |error: coding::InvalidSlug| ApiError::not_found(error.to_string());
    Ok((
        domain.parse().map_err(not_found)?,
        problem.parse().map_err(not_found)?,
    ))
}

fn unknown_problem(domain: &CodeDomainId, problem: &ProblemId) -> ApiError {
    ApiError::not_found(format!(
        "the problem set holds no problem {domain}/{problem}"
    ))
}

async fn code_domains(
    State(state): State<AppState>,
    query: Result<Query<PlayerQuery>, QueryRejection>,
) -> ApiResult<Json<Vec<CodeDomainSummary>>> {
    let Query(query) = query.map_err(|err| ApiError::not_found(err.body_text()))?;
    let player = query.player.as_deref().map(player_id).transpose()?;
    blocking(move || {
        let bests = match player {
            Some(id) => {
                state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
                state.store.code_bests(id)?
            }
            None => CodeBests::new(),
        };
        Ok(Json(code::summaries(&state.problems, &bests)))
    })
    .await
}

async fn code_problem(
    State(state): State<AppState>,
    Path((domain, problem)): Path<(String, String)>,
) -> ApiResult<Json<ProblemView>> {
    let (domain, problem) = code_ids(&domain, &problem)?;
    let found = state
        .problems
        .problem(&domain, &problem)
        .ok_or_else(|| unknown_problem(&domain, &problem))?;
    Ok(Json(code::view(found)))
}

async fn submit(
    State(state): State<AppState>,
    body: Result<Json<Submission>, JsonRejection>,
) -> ApiResult<Json<SubmissionResult>> {
    let invalid = |detail: String| ApiError::new(ErrorCode::InvalidSubmission, detail);
    let Json(submission) = body.map_err(|error| invalid(error.body_text()))?;
    if submission.code.len() > MAX_CODE_BYTES {
        return Err(invalid(format!(
            "the code has {} bytes and a submission holds at most {MAX_CODE_BYTES}",
            submission.code.len()
        )));
    }
    if submission.elapsed_ms > MAX_ELAPSED_MS {
        return Err(invalid(format!(
            "the elapsed time is {} ms and a submission takes at most {MAX_ELAPSED_MS} ms",
            submission.elapsed_ms
        )));
    }
    let problems = Arc::clone(&state.problems);
    let problem = problems
        .problem(&submission.domain, &submission.problem)
        .ok_or_else(|| unknown_problem(&submission.domain, &submission.problem))?;
    let player = submission.player;
    let known = {
        let state = state.clone();
        blocking(move || Ok(state.store.player(player)?.is_some())).await?
    };
    if !known {
        return Err(invalid(format!("no player has the id {player}")));
    }
    let verdict = state.judge.submit(problem, &submission.code).await;
    let failing = code::failing(problem, &verdict);
    let instructions = match verdict {
        Verdict::Accepted { instructions } => Some(instructions),
        Verdict::WrongAnswer { .. }
        | Verdict::CompileError { .. }
        | Verdict::RuntimeError { .. }
        | Verdict::TimeLimit
        | Verdict::MemoryLimit
        | Verdict::JudgeError { .. } => None,
    };
    let kind = verdict.kind();
    let target = problem.target_instructions;
    eprintln!(
        "submission judged player={player} problem={}/{} verdict={kind}",
        submission.domain, submission.problem
    );
    blocking(move || {
        let run = Run {
            player,
            domain: &submission.domain,
            problem: &submission.problem,
            verdict: kind,
            elapsed_ms: submission.elapsed_ms,
            instructions,
        };
        let recorded = state
            .store
            .record_run(&run, now_ms(), &state.problems)?
            .ok_or_else(|| invalid(format!("no player has the id {player}")))?;
        for earned in &recorded.earned {
            eprintln!("achievement earned player={player} id={earned}");
        }
        let earned = code_achievement_values(&state.problems)
            .into_iter()
            .filter(|achievement| recorded.earned.contains(&achievement.id))
            .collect();
        let solved = instructions.map(|instructions| CodeSolve {
            elapsed_ms: submission.elapsed_ms,
            instructions,
            efficient: instructions <= target,
            previous: recorded.previous,
        });
        Ok(Json(SubmissionResult {
            verdict,
            solved,
            earned,
            failing,
        }))
    })
    .await
}

fn code_achievement_values(problems: &ProblemSet) -> Vec<api::Achievement> {
    achievements::code_achievements(&problems.refs(), &problems.names())
}

async fn judge_status(State(state): State<AppState>) -> Json<JudgeStatus> {
    Json(if state.judge.ready().await {
        JudgeStatus::Ready
    } else {
        JudgeStatus::Unavailable
    })
}

async fn player_code(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<CodeProfile>> {
    let id = player_id(&id)?;
    blocking(move || {
        state.store.player(id)?.ok_or_else(|| unknown_player(id))?;
        let bests = state.store.code_bests(id)?;
        let achievements = state.store.code_achievements(id, &state.problems)?;
        Ok(Json(code::profile(&state.problems, &bests, achievements)))
    })
    .await
}
