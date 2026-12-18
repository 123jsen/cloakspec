//! Argument grammar. Execution and source selection live in dispatch.
use crate::{
    discover, doctor, draft, exercise, matrix, migration, snapshot, starter, versions,
    workflows::review,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

const HELP: &str = r#"CloakSpec · Test Keycloak permissions and token claims

Usage: cloakspec <COMMAND> [OPTIONS]

Everyday checks
  init       Create a local project. Try --example directory-sync
  test       Check a project or test a suite against one source
  review     Check access changes against a baseline and approved changes
  coverage   Find missing permissions (--rules) or service cases (--realm)

Prepare tests
  suite      Draft, generate, validate or inspect suite formats and profiles
  realm      Inspect a synthetic realm, diagnose setup or list supported versions

Specialized checks
  snapshot   Capture or compare observed permission decisions
  exercise   Check login and HTTP enforcement or preview POSTs with --dry-run
  migrate    Rehearse an upgrade on a new disposable database

Try a policy regression offline in an empty directory
  cloakspec init --example directory-sync
  cloakspec test
  Expect exit 1. Directory sync can delete users in the proposed fixture.
  For three identities, try cloakspec init --example permissions in a new folder.

Prepare a trusted synthetic realm
  cloakspec realm doctor realm.json
  cloakspec suite draft realm.json --guided

Use cloakspec <COMMAND> --help for inputs and formats.
  -h, --help      Show help
  -V, --version   Print version
Exit codes · 0 passed · 1 regression or gap · 2 incomplete run or setup error
"#;

#[derive(Parser)]
#[command(version,override_help=HELP)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
    /// Maximum parallel live workers per issuer. Ordered output, separate caches.
    #[arg(long,global=true,hide=true,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=8))]
    pub jobs: u8,
    /// Write a machine-readable report without raw claims.
    #[arg(long, global = true, hide = true)]
    pub json: bool,
    /// Write JUnit XML to stdout, with drift counted as a failure.
    #[arg(long, global = true, hide = true, conflicts_with = "json")]
    pub junit: bool,
}
#[derive(Subcommand)]
pub enum SuiteTask {
    /// Print an editor schema for YAML completion. Use validate for semantic checks.
    Schema {
        #[arg(default_value="suite",value_parser=["suite","matrix","operations"])]
        kind: String,
    },
    /// Draft a suite for selected public identities and optional scopes from a test realm.
    Draft(Box<draft::Options>),
    /// List built-in integration checks or inspect one recipe.
    Profiles {
        /// Recipe name from cloakspec suite profiles.
        name: Option<String>,
    },
    /// Check the suite syntax and rules without contacting Keycloak or reading credentials.
    Validate {
        /// YAML suite of reviewed identities and assertions.
        suite: PathBuf,
        /// Also check an approved change list against these case names.
        #[arg(long)]
        intent: Option<PathBuf>,
    },
    /// Generate permission cases from independent policy rules.
    Matrix(matrix::Options),
}

#[derive(Subcommand)]
pub enum RealmTask {
    /// Diagnose a synthetic import, its coverage and optionally your local test image.
    Doctor(doctor::Options),
    /// List supported disposable Keycloak versions and the default.
    Versions,
    /// Inventory clients, scopes, mappers and missing checks without starting a server.
    Discover(discover::Options),
}

#[derive(clap::Args)]
pub struct Source {
    /// JSON fixture file or http://127.0.0.1:PORT
    #[arg(long, conflicts_with = "realm")]
    pub source: Option<String>,
    /// Start one disposable Keycloak for a trusted synthetic import.
    #[arg(long)]
    pub realm: Option<PathBuf>,
    /// Keycloak image version for --realm.
    #[arg(long,requires="realm",value_parser=versions::parser())]
    pub image_version: Option<String>,
    /// Install a trusted provider JAR in a disposable container. Repeat for dependencies.
    #[arg(long, requires = "realm")]
    pub provider: Vec<PathBuf>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Prepare, validate and describe test suites.
    #[command(subcommand)]
    Suite(SuiteTask),
    /// Inspect a realm, diagnose prerequisites and list Keycloak versions.
    #[command(subcommand)]
    Realm(RealmTask),
    // The original flat command paths still accept existing automation.
    #[command(flatten)]
    LegacySuite(SuiteTask),
    #[command(flatten)]
    LegacyRealm(RealmTask),
    /// Create a new editable offline project. Existing paths are never overwritten.
    Init(starter::Starter),
    /// Check an offline project, or specify SUITE and a single source.
    Test {
        /// Project directory or suite file. Defaults to the current project or cloakspec-example.
        path: Option<PathBuf>,
        #[command(flatten)]
        input: Source,
    },
    /// Check service coverage with --realm or required permissions with --rules.
    Coverage {
        /// YAML suite to check. No policies or tokens are evaluated.
        suite: PathBuf,
        /// Synthetic test export defining the service and scope inventory.
        #[arg(long, required_unless_present = "rules", conflicts_with = "rules")]
        realm: Option<PathBuf>,
        /// Independent rules defining required permission checks.
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Extra policy modules used by --rules.
        #[arg(long, requires = "rules")]
        modules: Option<PathBuf>,
    },
    /// Review role, audience, claim and Authorization Services decisions.
    Review(review::Options),
    /// Sign in disposable users with PKCE, compare claims and optionally check local HTTP enforcement.
    Exercise(exercise::Options),
    /// Upgrade a new synthetic PostgreSQL database and compare both versions.
    Migrate(migration::Options),
    /// Record permission observations as JSON or compare with an independently reviewed baseline.
    Snapshot(snapshot::Options),
    #[command(hide = true)]
    Run {
        suite: PathBuf,
        #[command(flatten)]
        input: Source,
    },
    #[command(hide = true)]
    /// Fail on candidate contract failures or changes to watched claim paths.
    Compare {
        suite: PathBuf,
        /// JSON fixture file or loopback server.
        #[arg(long)]
        before: String,
        /// JSON fixture file or loopback server.
        #[arg(long)]
        after: String,
    },
}

// Single source for accepted report formats, help and misplaced flag errors.
// Global placement is retained for scripts that set a format before the command.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Formats {
    Fixed,
    Json,
    Reports,
}

fn options(name: &str) -> (Formats, &'static str) {
    match name {
        "init" => (
            Formats::Fixed,
            "Try cloakspec init --example directory-sync, then cloakspec test. Use --example permissions for three identities. Omit --example for the service audience project.",
        ),
        "draft" => (
            Formats::Fixed,
            "Writes YAML to stdout. Inspect the generated rules before using them in CI.",
        ),
        "doctor" => (
            Formats::Json,
            "From a trusted synthetic import\n  cloakspec realm doctor realm.json\n  cloakspec suite draft realm.json --guided\n  cloakspec realm doctor realm.json --suite suite.yaml --selected\n\nSave the draft to a new suite.yaml before the last step. Omit --selected for the whole inventory. Use --json for structured output. No tokens issued. For application routes, see cloakspec exercise --app-only --dry-run.",
        ),
        "discover" => (
            Formats::Json,
            "Check missing outputs before starting Keycloak\n  cloakspec realm discover realm.json --suite suite.yaml --fail-on-gaps\n\nWithout --fail-on-gaps, gaps are informational. Add --json for automation. Only use --labels on public-safe data.",
        ),
        "coverage" => (
            Formats::Json,
            "On the offline permission example\n  cloakspec coverage cloakspec-example/suite.yaml --rules cloakspec-example/rules.yaml\n\nExit 1 means a required check is absent or incorrect. Use --json for details. Use --realm for service client and scope coverage. Preview POSTs with cloakspec exercise --app-only --dry-run --rules MATRIX --requests OPERATIONS.",
        ),
        "matrix" => (
            Formats::Json,
            "Use --json for structured output. Check a suite with cloakspec coverage SUITE --rules RULES. To inspect application POSTs, see cloakspec exercise --help.",
        ),
        "snapshot" => (
            Formats::Json,
            "Capture and compare permission decisions in the offline example\n  cd cloakspec-example\n  cloakspec snapshot suite.yaml --source baseline.json > observed.json\n  cloakspec snapshot suite.yaml --source candidate.json --baseline observed.json\n\nChoose a fresh output path. Capture writes JSON and checks no expectations. Keep the same identities, targets and source kind when comparing. Use --json for comparison output and --jobs 1..8 for live collection.",
        ),
        "schema" => (Formats::Json, "Writes JSON to stdout."),
        "test" => (
            Formats::Reports,
            "Test a project\n  cloakspec test [DIRECTORY] [--json]\n  Reads suite.yaml, baseline.json, candidate.json and any required rules.yaml.\n  The permission starter should report two failing cases on its first run.\n\nTest one source\n  cloakspec test SUITE (--source FILE_OR_URL | --realm IMPORT) [--json | --junit] [--jobs 1..8]\n  Use --source with saved fixtures or a loopback issuer. A trusted synthetic\n  import with --realm starts disposable Keycloak. Compare two inputs with review.",
        ),
        "review" => (
            Formats::Reports,
            "Compare two local fixtures inside an offline project\n  cloakspec review suite.yaml --before baseline.json --after candidate.json\n\nEvaluate two trusted realm imports on an isolated Linux Docker host\n  cloakspec review suite.yaml --realms --before old-realm.json --after new-realm.json\n  Preload the images listed by cloakspec realm versions for the versions you select.\n\nReport options\n  --json    Print the versioned report. Add --json-errors for incomplete reviews.\n  --junit   Print JUnit XML instead.\n  --jobs    Use 1..8 live workers (default 1).\n\nUse --intent to check approved changes to roles, audiences or groups.\nWith --realms, add --rules MATRIX for scope binding coverage (text or JSON).\nFor offline permission coverage run cloakspec coverage SUITE --rules MATRIX.",
        ),
        "exercise" => (
            Formats::Reports,
            "Preview without Docker or HTTP\n  cloakspec exercise --app-only --dry-run --rules MATRIX --requests OPERATIONS [--realm IMPORT] [--json]\n\nGET and HEAD checks support --json or --junit. For isolated POSTs use --allow-writes --rules MATRIX --fixture ORIGIN with --app and --requests. Use --app-only without a suite if the application owns authorization. Only text or JSON can show write evidence. Use --jobs 1..8 for policy checks. POSTs are sequential.",
        ),
        "migrate" => (
            Formats::Reports,
            "Use a dedicated Linux Docker daemon. Preload postgres:16-alpine and both Keycloak images listed by cloakspec realm versions. The older issuer seeds a new database. The newer issuer upgrades that same database. No external database is accepted.\n\nChoose --json or --junit for structured reports. Use --jobs 1..8 for live collection (default 1).",
        ),
        "run" | "compare" => (
            Formats::Reports,
            "Choose --json or --junit for structured reports. Use --jobs 1..8 for live collection (default 1).",
        ),
        _ => (Formats::Json, "Use --json for a machine-readable report."),
    }
}

pub fn parse() -> Result<Cli, clap::Error> {
    use clap::Subcommand;
    use clap::{CommandFactory, FromArgMatches};
    let describe = |cmd: clap::Command| {
        // Preserve task-specific examples supplied by the command itself.
        if cmd.get_name() == "draft" {
            return cmd;
        }
        let (_, help) = options(cmd.get_name());
        cmd.after_help(help)
    };
    let command = Cli::command().mut_subcommands(|cmd| {
        let name = cmd.get_name();
        if SuiteTask::has_subcommand(name) || RealmTask::has_subcommand(name) {
            return describe(cmd).hide(true);
        }
        match name {
            "suite" | "realm" => cmd.mut_subcommands(describe),
            _ => describe(cmd),
        }
    });
    let matches = command.try_get_matches()?;
    let args = Cli::from_arg_matches(&matches)?;
    if let Some((parent, sub)) = matches.subcommand() {
        let name = sub.subcommand_name().unwrap_or(parent);
        let (formats, help) = options(name);
        // Clap validates conflicts within each command level before propagating
        // global options. Check the merged flags too, before any I/O or writes.
        let conflict = if args.json && args.junit {
            Some("choose one of --json or --junit")
        } else if name == "review" && sub.get_flag("markdown") && (args.json || args.junit) {
            Some("--markdown cannot be combined with --json or --junit")
        } else if name == "review" && sub.get_flag("json_errors") && !args.json {
            Some("--json-errors requires --json")
        } else if name == "review" && sub.contains_id("rules") && args.junit {
            Some("--rules does not support --junit")
        } else if args.json && formats == Formats::Fixed {
            Some("does not support --json")
        } else if args.junit && formats != Formats::Reports {
            Some("does not support --junit")
        } else {
            None
        };
        if let Some(message) = conflict {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                format!("{name} {message}. {help}\n"),
            ));
        }
    }
    Ok(args)
}

#[test]
fn every_command_is_in_the_task_list() {
    use clap::CommandFactory;
    for cmd in Cli::command().get_subcommands() {
        if SuiteTask::has_subcommand(cmd.get_name())
            || RealmTask::has_subcommand(cmd.get_name())
            || cmd.is_hide_set()
        {
            continue;
        }
        assert!(
            HELP.lines()
                .any(|line| line.split_whitespace().next() == Some(cmd.get_name())),
            "missing {}",
            cmd.get_name()
        );
    }
}
