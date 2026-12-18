mod application;
mod checks;
mod config;
mod coverage;
mod diagnose;
mod discover;
mod disposable;
mod doctor;
mod draft;
mod workflows;
use workflows::exercise;
mod input;
mod inventory;
mod live;
mod matrix;
mod migration;
mod oidc;
mod origin;
mod output;
mod permissions;
mod profiles;
mod project;
mod realm;
mod review;
mod snapshot;
mod starter;
mod suite;
mod terraform;
mod trace;
mod versions;

mod cli;
mod dispatch;
mod engine;
mod report_io;
use std::io::{self, Write};
use std::process::ExitCode;
// The CLI coordinates jobs with concurrent futures. Avoid creating one
// worker thread per logical CPU before even parsing --help.
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match cli::parse() {
        Ok(args) => args,
        Err(error) => {
            if let Err(write) = error
                .print()
                .map_err(report_io::OutputError)
                .and_then(|_| report_io::flush())
            {
                let _ = writeln!(io::stderr(), "cloakspec: {write}");
                return ExitCode::from(2);
            }
            return ExitCode::from(error.exit_code() as u8);
        }
    };
    let json_errors = matches!(&args.command, cli::Command::Review(o) if o.json_errors);
    let result = dispatch::run(args).await.and_then(|passed| {
        report_io::flush()?;
        Ok(passed)
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            if json_errors && !e.is::<report_io::OutputError>() {
                let error = match e.downcast_ref::<engine::MissingCase>() {
                    Some(missing) => serde_json::json!({"code":"missing_case","case":missing.0}),
                    None => serde_json::json!({"code":"review_incomplete"}),
                };
                if let Err(write) = writeln!(
                    report_io::Reporter,
                    "{}",
                    serde_json::json!({"error_version":1,"complete":false,"error":error})
                ) {
                    let _ = writeln!(io::stderr(), "cloakspec: {write}");
                }
            }
            let _ = writeln!(io::stderr(), "cloakspec: {e:#}");
            ExitCode::from(2)
        }
    }
}
