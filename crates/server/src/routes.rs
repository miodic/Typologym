use core::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use api::{
    ArticleSummary, Attempt, AttemptResult, Category, Domain, ErrorCode, Lang, LeaderboardEntry,
    NewAttempt, NewPlayer, ParagraphIdx, PassageId, PassageResponse, Player, PlayerId, PlayerName,
    Resume, SetLang, Stats,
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
use crate::store::stored_domain;
use crate::{AppState, stats};

pub fn router(state: AppState) -> Router {
    let site =
        ServeDir::new(&*state.site_dir).fallback(ServeFile::new(state.site_dir.join("index.html")));
    let api = Router::new()
        .route("/players", get(players).post(create_player))
        .route("/players/{id}/lang", put(set_lang))
        .route("/players/{id}/stats", get(player_stats))
        .route("/players/{id}/resume", get(player_resume))
        .route("/domains", get(domains))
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
            ErrorCode::InvalidName | ErrorCode::InvalidAttempt => StatusCode::BAD_REQUEST,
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

async fn player_stats(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Stats>> {
    let id = player_id(&id)?;
    blocking(move || {
        let player = state
            .store
            .player(id)?
            .ok_or_else(|| ApiError::not_found(format!("no player has the id {id}")))?;
        let attempts = state.store.attempts(id)?;
        Ok(Json(stats::build(&player, &attempts, &state.corpus)))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct LangQuery {
    lang: String,
}

async fn player_resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<LangQuery>, QueryRejection>,
) -> ApiResult<Json<Vec<Resume>>> {
    let id = player_id(&id)?;
    let Query(query) = query.map_err(|err| ApiError::not_found(err.body_text()))?;
    let lang: Lang = query
        .lang
        .parse()
        .map_err(|err: api::InvalidValue| ApiError::not_found(err.to_string()))?;
    blocking(move || {
        state
            .store
            .player(id)?
            .ok_or_else(|| ApiError::not_found(format!("no player has the id {id}")))?;
        let attempts = state.store.attempts(id)?;
        Ok(Json(stats::resume(&attempts, lang, &state.corpus)))
    })
    .await
}

async fn domains(State(state): State<AppState>) -> Json<Vec<Domain>> {
    Json(state.corpus.domains().to_vec())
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
    if id.domain != stored_domain() {
        return Err(ApiError::invalid_attempt(format!(
            "the store records attempts of the domain `{}` only, and {id} is not one",
            stored_domain()
        )));
    }
    blocking(move || {
        let entry = state
            .corpus
            .get(id.domain, id.qid, id.lang)
            .filter(|entry| entry.offers(id.category))
            .ok_or_else(|| ApiError::invalid_attempt(format!("the corpus does not offer {id}")))?;
        let article = entry.read()?;
        let valid = ValidAttempt::new(&new, &article).map_err(ApiError::invalid_attempt)?;
        let ended_ms = now_ms();
        let recorded = state.store.record(&valid, ended_ms)?.ok_or_else(|| {
            ApiError::invalid_attempt(format!("no player has the id {}", new.player))
        })?;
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
