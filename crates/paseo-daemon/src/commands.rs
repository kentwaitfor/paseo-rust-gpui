//! `paseo-daemon start`, `stop`, `restart` and `status`: what `paseo daemon` does with a daemon on this computer, in the
//! same words and with the same exit codes.
//!
//! They find the daemon by the lock file of its data folder, so each of them also works with a daemon that the other
//! program started.

mod client;
mod failure;
mod options;
mod restart;
mod start;
mod status;
mod stop;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Map, Value, json};

use self::failure::Failure;
use self::options::{Asked, Format, Order, Output, Wrong};

pub use self::options::Name;
pub use self::start::BACKGROUND;

/// How long to wait before looking again.
const PAUSE: Duration = Duration::from_millis(100);

/// What a command did.
struct Outcome {
    data: Map<String, Value>,
    /// The only thing that `--quiet` leaves.
    id: String,
    text: String,
}

/// `name` was the first argument.
#[tokio::main]
pub async fn run(name: Name, arguments: impl Iterator<Item = OsString>) -> ExitCode {
    let asked = options::read(name, arguments, |name| std::env::var(name).ok());
    let (said, output) = match asked {
        Ok(Asked::Help) => {
            print(io::stdout(), &options::help(name));
            return ExitCode::SUCCESS;
        }
        Ok(Asked::Do {
            home,
            order,
            output,
        }) => (follow(&home, order).await, output),
        Err(Wrong::Usage(text)) => {
            print(io::stderr(), &format!("error: {text}"));
            return ExitCode::FAILURE;
        }
        Err(Wrong::Use(failure, output)) => (Err(failure), output),
    };
    match said {
        Ok(outcome) => {
            print(io::stdout(), &outcome.show(output));
            ExitCode::SUCCESS
        }
        Err(failure) => {
            let color = output.color && io::stderr().is_terminal();
            print(io::stderr(), &failure.show(output.format, color));
            ExitCode::FAILURE
        }
    }
}

/// Everything that the program can be started for.
pub fn overview() {
    print(io::stdout(), &options::overview());
}

async fn follow(home: &Path, order: Order) -> Result<Outcome, Failure> {
    match order {
        Order::Start { limit } => start::start(home, limit).await,
        Order::Stop { limit, how } => stop::stop(home, limit, how).await,
        Order::Restart { limit, terminals } => restart::restart(home, limit, terminals).await,
        Order::Status => status::status(home).await,
    }
}

impl Outcome {
    fn show(&self, output: Output) -> String {
        match output.format {
            _ if output.quiet => self.id.clone(),
            Format::Text => self.text.clone(),
            Format::Json => pretty(&json!(self.data)),
        }
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Nobody has to listen.
fn print(mut to: impl Write, text: &str) {
    let _ = writeln!(to, "{text}");
}

/// A path as an argument in a hint.
fn quoted(path: &Path) -> String {
    json!(path.to_string_lossy()).to_string()
}
