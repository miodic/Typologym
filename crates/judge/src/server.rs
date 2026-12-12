use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use serde::Deserialize;

use crate::{Error, JudgeRequest, Problem, Sandbox, Verdict, run, verdict_kind};

const MAX_REQUEST: usize = 1 << 20;
const MAX_CONNECTIONS: usize = 8;
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const PONG: &[u8] = b"{\"pong\":true}\n";

#[derive(Deserialize)]
struct Submission {
    code: String,
    problem: Problem,
}

pub fn bind(path: &Path) -> Result<UnixListener, Error> {
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(Error::SocketInUse {
                path: path.to_path_buf(),
            });
        }
        fs::remove_file(path).map_err(|source| Error::Bind {
            path: path.to_path_buf(),
            source,
        })?;
    }
    UnixListener::bind(path).map_err(|source| Error::Bind {
        path: path.to_path_buf(),
        source,
    })
}

pub fn serve(listener: &UnixListener, sandbox: &Sandbox) -> io::Error {
    let running = Mutex::new(());
    let open = AtomicUsize::new(0);
    thread::scope(|scope| {
        loop {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return error,
            };
            if open.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                open.fetch_sub(1, Ordering::Relaxed);
                eprintln!("judge refused connection reason=busy open={MAX_CONNECTIONS}");
                let _ = refuse(stream);
                continue;
            }
            let (running, open) = (&running, &open);
            scope.spawn(move || {
                if let Err(error) = connection(stream, sandbox, running) {
                    eprintln!("judge connection failed error={error}");
                }
                open.fetch_sub(1, Ordering::Relaxed);
            });
        }
    })
}

fn refuse(mut stream: UnixStream) -> io::Result<()> {
    let verdict = Verdict::JudgeError {
        reason: format!("the judge already serves {MAX_CONNECTIONS} connections"),
    };
    write_verdict(&mut stream, &verdict)
}

fn connection(stream: UnixStream, sandbox: &Sandbox, running: &Mutex<()>) -> io::Result<()> {
    stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(MAX_REQUEST as u64 + 1)
            .read_until(b'\n', &mut line);
        match read {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(());
            }
            Err(error) => return Err(error),
        }
        if line.len() > MAX_REQUEST {
            let verdict = Verdict::JudgeError {
                reason: format!("the request exceeds {MAX_REQUEST} bytes"),
            };
            return write_verdict(&mut writer, &verdict);
        }
        if is_ping(&line) {
            writer.write_all(PONG)?;
            continue;
        }
        let verdict = judge_line(&line, sandbox, running);
        write_verdict(&mut writer, &verdict)?;
    }
}

fn is_ping(line: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Ping {
        ping: bool,
    }
    serde_json::from_slice::<Ping>(line).is_ok_and(|ping| ping.ping)
}

fn judge_line(line: &[u8], sandbox: &Sandbox, running: &Mutex<()>) -> Verdict {
    let submission = match serde_json::from_slice::<Submission>(line) {
        Ok(submission) => submission,
        Err(error) => {
            eprintln!("judge rejected request error={error}");
            return Verdict::JudgeError {
                reason: format!("the request is malformed: {error}"),
            };
        }
    };
    let Submission { code, problem } = submission;
    let request = JudgeRequest {
        code,
        function: problem.function.clone(),
        tests: problem.tests.iter().map(|test| test.args.clone()).collect(),
    };
    let _running = running.lock().unwrap_or_else(PoisonError::into_inner);
    let start = Instant::now();
    let verdict = run(&request, &problem, sandbox);
    let ms = start.elapsed().as_millis();
    let kind = verdict_kind(&verdict);
    if let Verdict::JudgeError { reason } = &verdict {
        eprintln!(
            "judge verdict={kind} function={} ms={ms} reason={reason:?}",
            request.function
        );
    } else {
        eprintln!("judge verdict={kind} function={} ms={ms}", request.function);
    }
    verdict
}

fn write_verdict(writer: &mut UnixStream, verdict: &Verdict) -> io::Result<()> {
    let mut line = serde_json::to_vec(verdict).map_err(io::Error::other)?;
    line.push(b'\n');
    writer.write_all(&line)
}
