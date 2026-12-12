use std::env;
use std::process::ExitCode;

use judge::{Config, Error, Sandbox, USAGE, bind, landlock_abi, self_test, serve};

fn main() -> ExitCode {
    match start() {
        Ok(error) => {
            eprintln!("typologym-judge: accepting connections failed: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            let mut report = format!("typologym-judge: {error}");
            let mut source = core::error::Error::source(&error);
            while let Some(cause) = source {
                report.push_str(": ");
                report.push_str(&cause.to_string());
                source = cause.source();
            }
            eprintln!("{report}");
            match error {
                Error::UnknownArgument(_) | Error::MissingValue(_) | Error::MissingPython => {
                    eprintln!("{USAGE}");
                    ExitCode::from(2)
                }
                Error::Python { .. }
                | Error::PythonLayout { .. }
                | Error::UnsupportedArch(_)
                | Error::LibraryDir { .. }
                | Error::Landlock(_)
                | Error::Seccomp(_)
                | Error::SelfTest { .. }
                | Error::SocketInUse { .. }
                | Error::Bind { .. } => ExitCode::FAILURE,
            }
        }
    }
}

fn start() -> Result<std::io::Error, Error> {
    let config = Config::from_args(env::args_os().skip(1))?;
    let sandbox = Sandbox::new(&config.python)?;
    self_test(&sandbox)?;
    let listener = bind(&config.socket)?;
    let abi = landlock_abi().map_or_else(|| "none".to_owned(), |abi| abi.to_string());
    eprintln!(
        "typologym-judge listening socket={} python={} landlock_abi={abi}",
        config.socket.display(),
        sandbox.python().display()
    );
    Ok(serve(&listener, &sandbox))
}
