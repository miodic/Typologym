//! One async function per code endpoint of the server.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use api::{
    CodeDomainId, CodeDomainSummary, CodeProfile, JudgeStatus, PlayerId, ProblemId, ProblemView,
    Submission, SubmissionResult,
};
use gloo_net::http::Request;

use crate::client::{Result, send, send_json};

pub(crate) async fn domains(player: Option<PlayerId>) -> Result<Vec<CodeDomainSummary>> {
    let url = match player {
        Some(id) => format!("/api/code/domains?player={id}"),
        None => String::from("/api/code/domains"),
    };
    send(Request::get(&url)).await
}

pub(crate) async fn problem(domain: CodeDomainId, problem: ProblemId) -> Result<ProblemView> {
    send(Request::get(&format!(
        "/api/code/problems/{domain}/{problem}"
    )))
    .await
}

pub(crate) async fn submit(submission: Submission) -> Result<SubmissionResult> {
    send_json(Request::post("/api/code/submissions"), &submission).await
}

pub(crate) async fn status() -> Result<JudgeStatus> {
    send(Request::get("/api/code/status")).await
}

pub(crate) async fn profile(player: PlayerId) -> Result<CodeProfile> {
    send(Request::get(&format!("/api/players/{player}/code"))).await
}
