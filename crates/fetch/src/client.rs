use core::time::Duration;
use std::thread;
use std::time::Instant;

use crate::{Error, Result};

const USER_AGENT: &str = "Typologym-corpus-fetch/0.1 (hobbyist-dev)";

const SPACING: Duration = Duration::from_secs(1);
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(10);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(120);
const RETRIES: u32 = 5;

#[derive(Debug)]
pub struct Client {
    agent: ureq::Agent,
    last: Option<Instant>,
}

impl Client {
    #[must_use]
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            // Why: a 429 has to reach the client as a response to show its `Retry-After` header.
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self { agent, last: None }
    }

    pub fn get(&mut self, url: &str, query: &[(&str, &str)]) -> Result<String> {
        let mut retries = 0;
        loop {
            if let Some(last) = self.last {
                thread::sleep(SPACING.saturating_sub(last.elapsed()));
            }
            let response = self
                .agent
                .get(url)
                .query_pairs(query.iter().copied())
                .call();
            self.last = Some(Instant::now());
            let mut response = response.map_err(|source| Error::Network {
                url: url.to_string(),
                source: Box::new(source),
            })?;
            let status = response.status().as_u16();
            eprintln!("request status={status} url={url} query={query:?}");
            match status {
                200 => {
                    return response
                        .body_mut()
                        .read_to_string()
                        .map_err(|source| Error::Network {
                            url: url.to_string(),
                            source: Box::new(source),
                        });
                }
                429 | 503 if retries < RETRIES => {
                    retries += 1;
                    let wait = retry_wait(
                        response
                            .headers()
                            .get("retry-after")
                            .and_then(|value| value.to_str().ok()),
                    );
                    eprintln!(
                        "rate limited status={status} wait_s={} retry={retries}",
                        wait.as_secs()
                    );
                    thread::sleep(wait);
                }
                _ => {
                    return Err(Error::Status {
                        url: url.to_string(),
                        status,
                    });
                }
            }
        }
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

fn retry_wait(header: Option<&str>) -> Duration {
    header
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(DEFAULT_RETRY_AFTER, Duration::from_secs)
        .min(MAX_RETRY_AFTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_wait_is_capped() {
        let cases = [
            (None, DEFAULT_RETRY_AFTER),
            (Some("x"), DEFAULT_RETRY_AFTER),
            (Some(" 7 "), Duration::from_secs(7)),
            (Some("120"), MAX_RETRY_AFTER),
            (Some("86400"), MAX_RETRY_AFTER),
        ];
        for (header, wait) in cases {
            assert_eq!(retry_wait(header), wait, "{header:?}");
        }
    }
}
