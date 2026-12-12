use core::time::Duration;
use std::thread;
use std::time::{Instant, SystemTime};

use crate::{Error, IpFamily, Result};

const USER_AGENT: &str = "Typologym-corpus-fetch/0.1 (hobbyist-dev)";

// Why: a stalled connection must not hang a run of several days.
const TIMEOUT: Duration = Duration::from_secs(180);

// Why: an unreachable address family must fail over to the other one within seconds.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

// Why: a broken `Retry-After` header must not park the run for days.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

pub(crate) const MAX_CADENCE_STEPS: u32 = 10;

pub(crate) const RETRY_AFTER_MARGIN: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cadence {
    base: Duration,
    steps: u32,
    once: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CadenceChange {
    Unchanged,
    Reset,
    Stepped,
    RetryAfter,
}

impl Cadence {
    #[must_use]
    pub(crate) const fn new(base: Duration) -> Self {
        Self {
            base,
            steps: 1,
            once: None,
        }
    }

    #[must_use]
    pub(crate) fn spacing(self) -> Duration {
        self.base.saturating_mul(self.steps)
    }

    pub(crate) fn next_wait(&mut self) -> Duration {
        self.once.take().unwrap_or_else(|| self.spacing())
    }

    #[must_use]
    pub(crate) fn peek_wait(self) -> Duration {
        self.once.unwrap_or_else(|| self.spacing())
    }

    pub(crate) fn rate_limited(&mut self, retry_after: Option<Duration>) -> CadenceChange {
        if let Some(wait) = retry_after {
            self.once = Some(wait.saturating_add(RETRY_AFTER_MARGIN));
            return CadenceChange::RetryAfter;
        }
        let before = self.steps;
        self.steps = (self.steps + 1).min(MAX_CADENCE_STEPS);
        if self.steps == before {
            CadenceChange::Unchanged
        } else {
            CadenceChange::Stepped
        }
    }

    pub(crate) fn succeeded(&mut self) -> CadenceChange {
        self.once = None;
        if self.steps == 1 {
            CadenceChange::Unchanged
        } else {
            self.steps = 1;
            CadenceChange::Reset
        }
    }
}

#[derive(Debug)]
pub struct Client {
    agent: ureq::Agent,
    cadence: Cadence,
    last: Option<Instant>,
    deadline: Option<SystemTime>,
}

impl Client {
    #[must_use]
    pub fn new(spacing: Duration, ip_family: IpFamily) -> Self {
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .ip_family(ip_family)
            // Why: a 429 has to reach the client as a response to show its `Retry-After` header.
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self {
            agent,
            cadence: Cadence::new(spacing),
            last: None,
            deadline: None,
        }
    }

    pub const fn set_deadline(&mut self, deadline: Option<SystemTime>) {
        self.deadline = deadline;
    }

    #[must_use]
    pub fn spacing(&self) -> Duration {
        self.cadence.spacing()
    }

    pub fn get(&mut self, url: &str, query: &[(&str, &str)]) -> Result<String> {
        self.send(url, |agent| {
            agent.get(url).query_pairs(query.iter().copied()).call()
        })
    }

    pub fn post_form(&mut self, url: &str, form: &[(&str, &str)]) -> Result<String> {
        self.send(url, |agent| agent.post(url).send_form(form.iter().copied()))
    }

    fn send(
        &mut self,
        url: &str,
        call: impl FnOnce(
            &ureq::Agent,
        )
            -> core::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<String> {
        if let Some(deadline) = self.deadline
            && SystemTime::now() + self.cadence.peek_wait() >= deadline
        {
            return Err(Error::Deadline);
        }
        self.wait();
        let response = call(&self.agent);
        let network = |source| Error::Network {
            url: url.to_string(),
            source: Box::new(source),
        };
        let result = match response {
            Err(source) => Err(network(source)),
            Ok(mut response) => {
                let status = response.status().as_u16();
                eprintln!("request status={status} url={url}");
                let retry_after = retry_after(
                    response
                        .headers()
                        .get("retry-after")
                        .and_then(|value| value.to_str().ok()),
                );
                if is_rate_limit(status, retry_after.is_some()) {
                    self.rate_limited(retry_after);
                    Err(Error::Status {
                        url: url.to_string(),
                        status,
                    })
                } else if status == 200 {
                    response.body_mut().read_to_string().map_err(network)
                } else {
                    Err(Error::Status {
                        url: url.to_string(),
                        status,
                    })
                }
            }
        };
        self.last = Some(Instant::now());
        if result.is_ok() && self.cadence.succeeded() == CadenceChange::Reset {
            eprintln!(
                "cadence change=reset spacing_s={}",
                self.cadence.spacing().as_secs()
            );
        }
        result
    }

    fn wait(&mut self) {
        let wait = self.cadence.next_wait();
        if let Some(last) = self.last {
            thread::sleep(wait.saturating_sub(last.elapsed()));
        }
    }

    fn rate_limited(&mut self, retry_after: Option<Duration>) {
        let change = self.cadence.rate_limited(retry_after);
        let change = match change {
            CadenceChange::Unchanged => "at-cap",
            CadenceChange::Reset => "reset",
            CadenceChange::Stepped => "stepped",
            CadenceChange::RetryAfter => "retry-after",
        };
        eprintln!(
            "cadence change={change} spacing_s={} next_wait_s={} retry_after_s={}",
            self.cadence.spacing().as_secs(),
            self.cadence.peek_wait().as_secs(),
            retry_after.map_or(0, |wait| wait.as_secs())
        );
    }
}

const fn is_rate_limit(status: u16, has_retry_after: bool) -> bool {
    status == 429 || (status == 503 && has_retry_after)
}

fn retry_after(header: Option<&str>) -> Option<Duration> {
    header
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|secs| Duration::from_secs(secs).min(MAX_RETRY_AFTER))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Duration = Duration::from_secs(60);

    #[test]
    fn cadence_without_retry_after_steps_up_to_ten_times_the_base() {
        let mut cadence = Cadence::new(BASE);
        assert_eq!(cadence.next_wait(), BASE);
        let mut waits = Vec::new();
        for _ in 0..12 {
            cadence.rate_limited(None);
            waits.push(cadence.next_wait().as_secs());
        }
        assert_eq!(
            waits,
            [120, 180, 240, 300, 360, 420, 480, 540, 600, 600, 600, 600]
        );
        assert_eq!(cadence.rate_limited(None), CadenceChange::Unchanged);
        assert_eq!(cadence.succeeded(), CadenceChange::Reset);
        assert_eq!(cadence.next_wait(), BASE);
        assert_eq!(cadence.succeeded(), CadenceChange::Unchanged);
        assert_eq!(cadence.rate_limited(None), CadenceChange::Stepped);
        assert_eq!(cadence.next_wait(), 2 * BASE);
    }

    #[test]
    fn cadence_with_retry_after_waits_exactly_retry_after_plus_margin_once() {
        let mut cadence = Cadence::new(BASE);
        assert_eq!(
            cadence.rate_limited(Some(Duration::from_secs(10))),
            CadenceChange::RetryAfter
        );
        assert_eq!(cadence.peek_wait(), Duration::from_secs(15));
        assert_eq!(cadence.next_wait(), Duration::from_secs(15));
        assert_eq!(cadence.next_wait(), BASE, "honored for one wait only");

        cadence.rate_limited(None);
        cadence.rate_limited(Some(Duration::from_secs(900)));
        assert_eq!(cadence.next_wait(), Duration::from_secs(905));
        assert_eq!(cadence.next_wait(), 2 * BASE);

        cadence.rate_limited(Some(Duration::from_secs(30)));
        assert_eq!(cadence.succeeded(), CadenceChange::Reset);
        assert_eq!(cadence.next_wait(), BASE);
    }

    #[test]
    fn a_request_that_would_start_after_the_deadline_is_not_sent() {
        let mut client = Client::new(BASE, IpFamily::Any);
        client.set_deadline(Some(SystemTime::now()));
        let result = client.get("https://en.wikipedia.org/w/api.php", &[]);
        assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
        let result = client.post_form("https://query.wikidata.org/sparql", &[]);
        assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    }

    #[test]
    fn rate_limit_is_429_or_503_with_retry_after() {
        let cases = [
            (429, false, true),
            (429, true, true),
            (503, true, true),
            (503, false, false),
            (500, true, false),
            (200, true, false),
            (404, false, false),
        ];
        for (status, has_retry_after, expected) in cases {
            assert_eq!(
                is_rate_limit(status, has_retry_after),
                expected,
                "{status} {has_retry_after}"
            );
        }
    }

    #[test]
    fn retry_after_takes_seconds_and_is_capped() {
        let cases = [
            (None, None),
            (Some("x"), None),
            (Some("Wed, 21 Oct 2015 07:28:00 GMT"), None),
            (Some(" 7 "), Some(Duration::from_secs(7))),
            (Some("86400"), Some(MAX_RETRY_AFTER)),
        ];
        for (header, wait) in cases {
            assert_eq!(retry_after(header), wait, "{header:?}");
        }
    }
}
