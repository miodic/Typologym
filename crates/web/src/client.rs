//! One async function per endpoint of the server's JSON API, over gloo-net.
//!
//! An answer outside 2xx carries an `api::Error`, and one whose body is no `api::Error` is `Failure::Network`, as is a dropped connection.
//! A 2xx answer whose body does not parse is `Failure::Unexpected`.

use alloc::string::String;
use alloc::vec::Vec;

use api::{
    AchievementState, AttemptResult, ChallengeRequest, Domain, DomainId, DomainLibrary, ErrorCode,
    LeaderboardEntry, NewAttempt, NewPlayer, ParagraphIdx, PassageId, PassageResponse, Player,
    PlayerId, Profile, Resume, SetLang,
};
use corpus::Lang;
use gloo_net::http::{Request, RequestBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    Api(ErrorCode),
    Network,
    Unexpected,
}

pub(crate) type Result<T> = core::result::Result<T, Failure>;

pub(crate) async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    fetch(request.build().map_err(|_| Failure::Network)?).await
}

pub(crate) async fn send_json<T: DeserializeOwned>(
    request: RequestBuilder,
    body: &(impl Serialize + ?Sized),
) -> Result<T> {
    fetch(request.json(body).map_err(|_| Failure::Network)?).await
}

async fn fetch<T: DeserializeOwned>(request: Request) -> Result<T> {
    let response = request.send().await.map_err(|_| Failure::Network)?;
    let body = response.text().await.map_err(|_| Failure::Network)?;
    answer(response.ok(), &body)
}

fn answer<T: DeserializeOwned>(ok: bool, body: &str) -> Result<T> {
    if ok {
        return serde_json::from_str(body).map_err(|_| Failure::Unexpected);
    }
    match serde_json::from_str::<api::Error>(body) {
        Ok(error) => Err(Failure::Api(error.code)),
        Err(_) => Err(Failure::Network),
    }
}

pub(crate) async fn players() -> Result<Vec<Player>> {
    send(Request::get("/api/players")).await
}

pub(crate) async fn create_player(name: String) -> Result<Player> {
    send_json(Request::post("/api/players"), &NewPlayer { name }).await
}

pub(crate) async fn set_lang(player: PlayerId, lang: Lang) -> Result<Player> {
    let url = alloc::format!("/api/players/{player}/lang");
    send_json(Request::put(&url), &SetLang { lang }).await
}

pub(crate) async fn domains() -> Result<Vec<Domain>> {
    send(Request::get("/api/domains")).await
}

/// The articles of `domain` in `lang`, with the marks of `player` and of their challenge.
pub(crate) async fn library(
    domain: DomainId,
    player: Option<PlayerId>,
    lang: Lang,
) -> Result<DomainLibrary> {
    let url = alloc::format!("/api/domains/{domain}/library");
    let player = player.map(|id| alloc::format!("{id}"));
    let request = Request::get(&url)
        .query([("lang", lang.as_str())])
        .query(player.as_deref().map(|id| ("player", id)));
    send(request).await
}

pub(crate) async fn set_challenge(player: PlayerId, challenge: Option<PlayerId>) -> Result<Player> {
    let url = alloc::format!("/api/players/{player}/challenge");
    send_json(Request::put(&url), &ChallengeRequest { challenge }).await
}

pub(crate) async fn achievements(player: PlayerId) -> Result<Vec<AchievementState>> {
    send(Request::get(&alloc::format!(
        "/api/players/{player}/achievements"
    )))
    .await
}

pub(crate) async fn passage(id: PassageId, from: Option<ParagraphIdx>) -> Result<PassageResponse> {
    let url = match from {
        Some(from) => alloc::format!("/api/passages/{id}?from={from}"),
        None => alloc::format!("/api/passages/{id}"),
    };
    send(Request::get(&url)).await
}

pub(crate) async fn record(attempt: NewAttempt) -> Result<AttemptResult> {
    send_json(Request::post("/api/attempts"), &attempt).await
}

pub(crate) async fn stats(player: PlayerId) -> Result<Profile> {
    send(Request::get(&alloc::format!("/api/players/{player}/stats"))).await
}

pub(crate) async fn resume(player: PlayerId, domain: DomainId, lang: Lang) -> Result<Vec<Resume>> {
    let url = alloc::format!("/api/players/{player}/resume");
    send(Request::get(&url).query([("lang", lang.as_str()), ("domain", domain.as_str())])).await
}

pub(crate) async fn leaderboard(id: PassageId) -> Result<Vec<LeaderboardEntry>> {
    send(Request::get(&alloc::format!("/api/leaderboard/{id}"))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_maps_status_and_body() {
        assert_eq!(answer::<u32>(true, "7"), Ok(7));
        assert_eq!(answer::<u32>(true, "{}"), Err(Failure::Unexpected));
        assert_eq!(answer::<u32>(true, ""), Err(Failure::Unexpected));
        assert_eq!(
            answer::<u32>(false, r#"{"code":"name_taken","detail":"x"}"#),
            Err(Failure::Api(ErrorCode::NameTaken))
        );
        assert_eq!(answer::<u32>(false, "Bad Gateway"), Err(Failure::Network));
    }
}
