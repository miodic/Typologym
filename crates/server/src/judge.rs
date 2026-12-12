use alloc::sync::Arc;
use core::time::Duration;
use std::io;
use std::path::{Path, PathBuf};

use coding::{Problem, Verdict};
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;
use tokio::time::timeout;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
// Why: the judge reads at most 1 MiB of harness output, so its verdict line stays below twice that.
const MAX_ANSWER: usize = 2 << 20;

#[derive(Debug, Clone)]
pub struct Judge {
    socket: Arc<Path>,
    answer_timeout: Duration,
}

#[derive(Serialize)]
struct Request<'a> {
    code: &'a str,
    problem: &'a Problem,
}

#[derive(Deserialize)]
struct Pong {
    pong: bool,
}

impl Judge {
    #[must_use]
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket: socket.into(),
            answer_timeout: ANSWER_TIMEOUT,
        }
    }

    #[must_use]
    pub const fn with_answer_timeout(mut self, answer_timeout: Duration) -> Self {
        self.answer_timeout = answer_timeout;
        self
    }

    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub(crate) async fn submit(&self, problem: &Problem, code: &str) -> Verdict {
        let request = Request { code, problem };
        let answer = match serde_json::to_vec(&request) {
            Ok(mut line) => {
                line.push(b'\n');
                self.exchange(&line).await
            }
            Err(error) => Err(format!("encoding the request failed: {error}")),
        };
        let verdict = answer.and_then(|line| {
            serde_json::from_slice::<Verdict>(&line)
                .map_err(|error| format!("the judge answered with an unreadable verdict: {error}"))
        });
        verdict.unwrap_or_else(|reason| {
            eprintln!(
                "warn judge call failed socket={} reason={reason:?}",
                self.socket.display()
            );
            Verdict::JudgeError { reason }
        })
    }

    pub(crate) async fn ready(&self) -> bool {
        self.exchange(b"{\"ping\":true}\n")
            .await
            .is_ok_and(|line| serde_json::from_slice::<Pong>(&line).is_ok_and(|pong| pong.pong))
    }

    async fn exchange(&self, line: &[u8]) -> Result<Vec<u8>, String> {
        let shown = self.socket.display();
        let stream = timeout(CONNECT_TIMEOUT, UnixStream::connect(&*self.socket))
            .await
            .map_err(|_| {
                format!(
                    "connecting to the judge at {shown} took longer than {} s",
                    CONNECT_TIMEOUT.as_secs()
                )
            })?
            .map_err(|error| format!("connecting to the judge at {shown} failed: {error}"))?;
        timeout(self.answer_timeout, async {
            write_all(&stream, line).await?;
            read_line(&stream).await
        })
        .await
        .map_err(|_| {
            format!(
                "the judge sent no answer within {} ms",
                self.answer_timeout.as_millis()
            )
        })?
        .map_err(|error| format!("talking to the judge at {shown} failed: {error}"))
    }
}

async fn write_all(stream: &UnixStream, mut rest: &[u8]) -> io::Result<()> {
    while !rest.is_empty() {
        stream.writable().await?;
        match stream.try_write(rest) {
            Ok(written) => rest = rest.get(written..).unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

async fn read_line(stream: &UnixStream) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        stream.readable().await?;
        let read = match stream.try_read(&mut chunk) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the judge closed the connection before it answered",
                ));
            }
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            Err(error) => return Err(error),
        };
        let start = line.len();
        line.extend_from_slice(chunk.get(..read).unwrap_or_default());
        if let Some(end) = line
            .get(start..)
            .and_then(|new| new.iter().position(|&b| b == b'\n'))
        {
            line.truncate(start + end);
            return Ok(line);
        }
        if line.len() > MAX_ANSWER {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the judge answer exceeds {MAX_ANSWER} bytes"),
            ));
        }
    }
}
