use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::fmt::Write as _;
use core::time::Duration;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use landlock::{
    ABI, Access, AccessFs, AccessNet, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreated,
    RulesetCreatedAttr, Scope,
};
use seccompiler::{
    SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule,
    sock_filter,
};
use serde::Serialize;

use crate::Error;

const HARNESS: &str = include_str!("harness.py");

pub(crate) const WALL_LIMIT: Duration = Duration::from_secs(5);
pub(crate) const STDOUT_CAP: usize = 1 << 20;
const STDERR_CAP: usize = 4096;
const AS_LIMIT: u64 = 256 * 1024 * 1024;
const CPU_SOFT_SECS: u64 = 2;
const CPU_HARD_SECS: u64 = 3;
const NOFILE_LIMIT: u64 = 64;
const WAIT_POLL: Duration = Duration::from_millis(5);

const LIBRARY_DIRS: &[&str] = &["/lib", "/lib64", "/usr/lib", "/usr/lib64"];

const LANDLOCK_TARGET: ABI = ABI::V7;
const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;

#[derive(Debug)]
pub struct Sandbox {
    python: PathBuf,
    root: PathBuf,
    ruleset: RulesetCreated,
    stage1: Arc<[sock_filter]>,
    stage2_hex: Box<str>,
    checks: PythonChecks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PythonChecks {
    On,
    Off,
}

#[derive(Debug)]
pub(crate) enum Exit {
    Output(Vec<u8>),
    Failed { code: Option<i32>, stderr: String },
    Signal(i32),
    WallLimit,
    OutputLimit,
    Start(io::Error),
}

impl Sandbox {
    pub fn new(python: &Path) -> Result<Self, Error> {
        let python = fs::canonicalize(python).map_err(|source| Error::Python {
            path: python.to_path_buf(),
            source,
        })?;
        let root = python
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| Error::PythonLayout {
                path: python.clone(),
            })?
            .to_path_buf();
        let ruleset = ruleset(&root)?;
        let stage1 = filter(Stage::Startup)?;
        let stage2 = filter(Stage::Solution)?;
        Ok(Self {
            python,
            root,
            ruleset,
            stage1: stage1.into(),
            stage2_hex: to_hex(&stage2).into(),
            checks: PythonChecks::On,
        })
    }

    #[must_use]
    pub fn without_python_checks(mut self) -> Self {
        self.checks = PythonChecks::Off;
        self
    }

    pub fn python(&self) -> &Path {
        &self.python
    }

    pub(crate) const fn checks(&self) -> PythonChecks {
        self.checks
    }

    pub(crate) fn stage2_hex(&self) -> &str {
        &self.stage2_hex
    }

    pub(crate) fn execute(&self, input: &[u8]) -> Exit {
        let ruleset = match self.ruleset.try_clone() {
            Ok(ruleset) => ruleset,
            Err(error) => return Exit::Start(error),
        };
        let mut cmd = Command::new(&self.python);
        // Why: `-I` makes CPython ignore the PYTHONHASHSEED that keeps the counts deterministic.
        cmd.args(["-P", "-s", "-S", "-B", "-c", HARNESS])
            .env_clear()
            .env("PYTHONHASHSEED", "0")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut ruleset = Some(ruleset);
        let stage1 = Arc::clone(&self.stage1);
        // SAFETY: The closure only makes async-signal-safe syscalls on data built before the fork and allocates nothing.
        unsafe {
            cmd.pre_exec(move || confine(&mut ruleset, &stage1));
        }
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(error) => return Exit::Start(error),
        };
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Exit::Start(io::Error::other("the interpreter has no piped stdio"));
        };
        supervise(&mut child, input, stdin, stdout, stderr)
    }
}

fn supervise(
    child: &mut Child,
    input: &[u8],
    mut stdin: impl Write + Send,
    stdout: ChildStdout,
    stderr: ChildStderr,
) -> Exit {
    let deadline = Instant::now() + WALL_LIMIT;
    thread::scope(|scope| {
        scope.spawn(move || {
            let _ = stdin.write_all(input);
        });
        let (tx, rx) = mpsc::channel();
        let out = scope.spawn(move || read_capped(stdout, &tx));
        let err = scope.spawn(move || read_tail(stderr));
        let mut limit = match rx.recv_timeout(WALL_LIMIT) {
            Ok(Stdout::Over) => {
                let _ = child.kill();
                Some(Limit::Output)
            }
            Ok(Stdout::Closed) | Err(mpsc::RecvTimeoutError::Disconnected) => None,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                Some(Limit::Wall)
            }
        };
        let status = wait_until(child, deadline, &mut limit);
        let stdout = out.join().unwrap_or_default();
        let stderr = err.join().unwrap_or_default();
        match (limit, status) {
            (Some(Limit::Wall), _) => Exit::WallLimit,
            (Some(Limit::Output), _) => Exit::OutputLimit,
            (None, Err(error)) => Exit::Start(error),
            (None, Ok(status)) => exit(status, stdout, &stderr),
        }
    })
}

fn exit(status: ExitStatus, stdout: Vec<u8>, stderr: &[u8]) -> Exit {
    if let Some(signal) = status.signal() {
        return Exit::Signal(signal);
    }
    if status.success() {
        return Exit::Output(stdout);
    }
    Exit::Failed {
        code: status.code(),
        stderr: String::from_utf8_lossy(stderr).into_owned(),
    }
}

#[derive(Debug, Clone, Copy)]
enum Limit {
    Wall,
    Output,
}

#[derive(Debug, Clone, Copy)]
enum Stdout {
    Closed,
    Over,
}

fn read_capped(stdout: ChildStdout, done: &mpsc::Sender<Stdout>) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut capped = stdout.take(STDOUT_CAP as u64 + 1);
    let _ = capped.read_to_end(&mut buf);
    if buf.len() > STDOUT_CAP {
        let _ = done.send(Stdout::Over);
        buf.truncate(STDOUT_CAP);
    } else {
        let _ = done.send(Stdout::Closed);
    }
    buf
}

fn read_tail(mut stderr: ChildStderr) -> Vec<u8> {
    let mut tail = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        match stderr.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > STDERR_CAP {
                    tail.drain(..tail.len() - STDERR_CAP);
                }
            }
        }
    }
    tail
}

fn wait_until(
    child: &mut Child,
    deadline: Instant,
    limit: &mut Option<Limit>,
) -> io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if limit.is_none() && Instant::now() >= deadline {
            child.kill()?;
            *limit = Some(Limit::Wall);
        }
        thread::sleep(WAIT_POLL);
    }
}

fn confine(ruleset: &mut Option<RulesetCreated>, stage1: &[sock_filter]) -> io::Result<()> {
    set_rlimit(libc::RLIMIT_AS, AS_LIMIT, AS_LIMIT)?;
    set_rlimit(libc::RLIMIT_CPU, CPU_SOFT_SECS, CPU_HARD_SECS)?;
    set_rlimit(libc::RLIMIT_CORE, 0, 0)?;
    set_rlimit(libc::RLIMIT_NPROC, 0, 0)?;
    set_rlimit(libc::RLIMIT_FSIZE, 0, 0)?;
    set_rlimit(libc::RLIMIT_NOFILE, NOFILE_LIMIT, NOFILE_LIMIT)?;
    // SAFETY: PR_SET_NO_NEW_PRIVS takes integer arguments only.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if let Some(ruleset) = ruleset.take() {
        ruleset
            .restrict_self()
            .map_err(|_| io::Error::from_raw_os_error(libc::EPERM))?;
    }
    seccompiler::apply_filter(stage1).map_err(|_| io::Error::from_raw_os_error(libc::EPERM))
}

fn set_rlimit(resource: libc::__rlimit_resource_t, soft: u64, hard: u64) -> io::Result<()> {
    let limit = libc::rlimit {
        rlim_cur: soft,
        rlim_max: hard,
    };
    // SAFETY: `limit` is a valid rlimit that outlives the call.
    if unsafe { libc::setrlimit(resource, &raw const limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn ruleset(root: &Path) -> Result<RulesetCreated, Error> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir | AccessFs::Execute;
    let mut ruleset = Ruleset::default()
        .handle_access(AccessFs::from_all(LANDLOCK_TARGET))?
        .handle_access(AccessNet::from_all(LANDLOCK_TARGET))?
        .scope(Scope::from_all(LANDLOCK_TARGET))?
        .create()?;
    let dirs = core::iter::once(root).chain(
        LIBRARY_DIRS
            .iter()
            .map(Path::new)
            .filter(|dir| dir.is_dir()),
    );
    for dir in dirs {
        let fd = PathFd::new(dir).map_err(|source| Error::LibraryDir {
            path: dir.to_path_buf(),
            source,
        })?;
        ruleset = ruleset.add_rule(PathBeneath::new(fd, read))?;
    }
    Ok(ruleset)
}

pub fn landlock_abi() -> Option<u32> {
    // SAFETY: The version query passes the null attribute pointer of size 0 that the kernel ABI defines.
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            core::ptr::null::<u8>(),
            0_usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    u32::try_from(version).ok().filter(|&v| v > 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Startup,
    Solution,
}

const OPEN_WRITE_MASK: u64 =
    (libc::O_ACCMODE | libc::O_CREAT | libc::O_TRUNC | libc::O_APPEND) as u64;

#[cfg(target_arch = "x86_64")]
const STARTUP_SYSCALLS: &[i64] = &[
    libc::SYS_execve,
    libc::SYS_arch_prctl,
    libc::SYS_set_tid_address,
    libc::SYS_set_robust_list,
    libc::SYS_rseq,
    libc::SYS_stat,
    libc::SYS_lstat,
    libc::SYS_newfstatat,
    libc::SYS_access,
    libc::SYS_getcwd,
    libc::SYS_readlink,
    libc::SYS_readlinkat,
    libc::SYS_getdents64,
];

#[cfg(target_arch = "aarch64")]
const STARTUP_SYSCALLS: &[i64] = &[
    libc::SYS_execve,
    libc::SYS_set_tid_address,
    libc::SYS_set_robust_list,
    libc::SYS_rseq,
    libc::SYS_newfstatat,
    libc::SYS_faccessat,
    libc::SYS_faccessat2,
    libc::SYS_getcwd,
    libc::SYS_readlinkat,
    libc::SYS_getdents64,
];

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const SYSCALLS: &[i64] = &[
    libc::SYS_read,
    libc::SYS_write,
    libc::SYS_close,
    libc::SYS_fstat,
    libc::SYS_lseek,
    libc::SYS_pread64,
    libc::SYS_mmap,
    libc::SYS_munmap,
    libc::SYS_mremap,
    libc::SYS_mprotect,
    libc::SYS_madvise,
    libc::SYS_brk,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_sigaltstack,
    libc::SYS_futex,
    libc::SYS_getrandom,
    libc::SYS_clock_gettime,
    libc::SYS_clock_getres,
    libc::SYS_gettimeofday,
    libc::SYS_exit,
    libc::SYS_exit_group,
    libc::SYS_getpid,
    libc::SYS_gettid,
    libc::SYS_getppid,
    libc::SYS_getuid,
    libc::SYS_geteuid,
    libc::SYS_getgid,
    libc::SYS_getegid,
    libc::SYS_fcntl,
    libc::SYS_sched_yield,
];

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn filter(_stage: Stage) -> Result<Vec<sock_filter>, Error> {
    Err(Error::UnsupportedArch(std::env::consts::ARCH))
}

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn filter(stage: Stage) -> Result<Vec<sock_filter>, Error> {
    let arch = std::env::consts::ARCH
        .try_into()
        .map_err(|_| Error::UnsupportedArch(std::env::consts::ARCH))?;
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = SYSCALLS
        .iter()
        .map(|&syscall| (syscall, Vec::new()))
        .collect();
    // Why: CPython checks isatty with TCGETS and toggles close-on-exec with FIOCLEX and FIONCLEX.
    rules.insert(
        libc::SYS_ioctl,
        [libc::TCGETS, libc::FIOCLEX, libc::FIONCLEX]
            .into_iter()
            .map(|request| rule([arg_eq(1, SeccompCmpArgLen::Dword, request)]))
            .collect(),
    );
    // Why: prlimit64 with pid 0 and a null new limit only reads the own limits.
    rules.insert(
        libc::SYS_prlimit64,
        vec![rule([
            arg_eq(0, SeccompCmpArgLen::Dword, 0),
            arg_eq(2, SeccompCmpArgLen::Qword, 0),
        ])],
    );
    if stage == Stage::Startup {
        rules.extend(
            STARTUP_SYSCALLS
                .iter()
                .map(|&syscall| (syscall, Vec::new())),
        );
        rules.insert(libc::SYS_openat, vec![rule([read_only(2)])]);
        #[cfg(target_arch = "x86_64")]
        rules.insert(libc::SYS_open, vec![rule([read_only(1)])]);
        // Why: the harness installs the second stage through prctl PR_SET_SECCOMP.
        rules.insert(
            libc::SYS_prctl,
            vec![rule([arg_eq(
                0,
                SeccompCmpArgLen::Dword,
                libc::PR_SET_SECCOMP as u64,
            )])],
        );
    }
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )
    .map_err(Error::Seccomp)?;
    filter.try_into().map_err(Error::Seccomp)
}

#[track_caller]
fn rule<const N: usize>(conditions: [SeccompCondition; N]) -> SeccompRule {
    SeccompRule::new(conditions.into()).expect("every rule here holds at least one condition")
}

#[track_caller]
fn arg_eq(arg: u8, len: SeccompCmpArgLen, value: u64) -> SeccompCondition {
    SeccompCondition::new(arg, len, SeccompCmpOp::Eq, value)
        .expect("every argument index here is below 6")
}

#[track_caller]
fn read_only(arg: u8) -> SeccompCondition {
    SeccompCondition::new(
        arg,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::MaskedEq(OPEN_WRITE_MASK),
        0,
    )
    .expect("every argument index here is below 6")
}

fn to_hex(program: &[sock_filter]) -> String {
    let mut hex = String::with_capacity(program.len() * 16);
    for insn in program {
        let bytes = insn
            .code
            .to_ne_bytes()
            .into_iter()
            .chain([insn.jt, insn.jf])
            .chain(insn.k.to_ne_bytes());
        for byte in bytes {
            let _ = write!(hex, "{byte:02x}");
        }
    }
    hex
}
