//! Create a local fixture project. Keep tutorial scenarios out of the test engine.
use crate::report_io::Reporter;
use crate::suite::segment;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::json;
use std::{fs, io::Write, path::PathBuf};

#[derive(Args)]
pub struct Starter {
    /// New directory. Existing files and directories are never replaced.
    #[arg(default_value = "cloakspec-example")]
    directory: PathBuf,
    /// Choose the directory sync quickstart, a three-identity permission policy or an audience check.
    #[arg(long,value_parser=["directory-sync","permissions","audience"],conflicts_with="invoices")]
    example: Option<String>,
    #[arg(long,hide=true, conflicts_with_all=["client","role","audience"])]
    invoices: bool,
    /// Public service client ID for the audience example.
    #[arg(long)]
    client: Option<String>,
    /// Expected audience and client that owns the role.
    #[arg(long)]
    audience: Option<String>,
    /// Expected client role.
    #[arg(long)]
    role: Option<String>,
}

fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"./-_".contains(&b))
    {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Starter {
    pub fn create(self) -> Result<()> {
        let Self {
            directory,
            invoices,
            example,
            client,
            audience,
            role,
        } = self;
        let directory_sync = example.as_deref() == Some("directory-sync");
        let permissions = invoices || directory_sync || example.as_deref() == Some("permissions");
        ensure!(
            !permissions || (client.is_none() && audience.is_none() && role.is_none()),
            "--client, --audience and --role configure the audience example only"
        );
        let client = client.unwrap_or_else(|| "reports".into());
        let audience = audience.unwrap_or_else(|| "dashboard".into());
        let role = role.unwrap_or_else(|| "exporter".into());
        for (flag, value) in [
            ("client", &client),
            ("audience", &audience),
            ("role", &role),
        ] {
            ensure!(
                segment(value)
                    && !value.contains('~')
                    && value.len() <= 64
                    && value.matches('.').count() <= 1,
                "use a public --{flag} label up to 64 characters (letters, digits, _ or - and at most one dot)"
            );
        }
        let folder = directory
            .to_str()
            .filter(|s| !s.contains(char::is_control))
            .context("use a printable UTF-8 directory name")?;
        let bin = std::env::args_os()
            .next()
            .and_then(|s| s.into_string().ok())
            .unwrap_or_else(|| "cloakspec".into());
        let bin = quote(&bin);
        let dir = if folder.starts_with('-') {
            quote(&format!("./{folder}"))
        } else {
            quote(folder)
        };
        let write = |files: &[(&str, &str)]| -> Result<()> {
            fs::create_dir(&directory).with_context(|| {
                format!("cannot create {folder}. Choose a new directory under an existing parent")
            })?;
            for (file, body) in files {
                let path = directory.join(file);
                let mut output = fs::File::create_new(&path)
                    .with_context(|| format!("cannot create {}", path.display()))?;
                writeln!(output, "{}", body.trim_end())
                    .with_context(|| format!("cannot write {}", path.display()))?;
            }
            Ok(())
        };
        if directory_sync {
            write(&[
                (
                    "rules.yaml",
                    include_str!("../examples/directory-sync/rules.yaml"),
                ),
                (
                    "suite.yaml",
                    include_str!("../examples/directory-sync/suite.yaml"),
                ),
                (
                    "baseline.json",
                    include_str!("../examples/directory-sync/baseline.json"),
                ),
                (
                    "candidate.json",
                    include_str!("../examples/directory-sync/candidate.json"),
                ),
            ])?;
            writeln!(
                Reporter,
                "Created an offline directory sync project in {folder}.\n  {bin} test {dir}\nExpect one failure (exit 1). In {folder}/candidate.json change the delete decision to deny. Leave read allowed and run the same command again."
            )?;
            return Ok(());
        }
        if permissions {
            write(&crate::project::files())?;
            writeln!(
                Reporter,
                "Created the offline invoice project in {folder}. Only Manager may refund.\n  {bin} test {dir}\nExpect two failures (exit 1). In {folder}/candidate.json change the refund decision for Viewer and Background worker to deny. Leave Manager unchanged and run the same command again."
            )?;
            return Ok(());
        }
        let other = if audience == "account" {
            "other-api"
        } else {
            "account"
        };
        let suite = format!(
            r#"realm: lab
cases:
  - name: Service
    client: "{client}"
    secret_env: CLOAKSPEC_CLIENT_SECRET
    expect:
      - path: /aud
        check: {{op: contains, value: ["{audience}"]}}
      - path: /resource_access/{audience}/roles
        check: {{op: exact_set, value: ["{role}"]}}
"#
        );
        let mut claims = json!({"Service": {
            "aud": [other, audience],
            "resource_access": {(audience.clone()): {"roles": [role]}}
        }});
        let baseline = serde_json::to_string_pretty(&claims)?;
        let extra = if audience == "inventory" {
            "shipping"
        } else {
            "inventory"
        };
        let intent =
            format!("changes:\n  - {{case: Service, action: add, kind: audience, value: {extra}}}");
        claims["Service"]["aud"] = json!([other, audience, extra]);
        let intended = serde_json::to_string_pretty(&claims)?;
        claims["Service"]["realm_access"] = json!({"roles":["unplanned"]});
        let mixed = serde_json::to_string_pretty(&claims)?;
        claims["Service"]
            .as_object_mut()
            .unwrap()
            .remove("realm_access");
        claims["Service"]["aud"] = json!([other]);
        let candidate = serde_json::to_string_pretty(&claims)?;

        write(&[
            ("suite.yaml", suite.trim_end()),
            ("baseline.json", &baseline),
            ("candidate.json", &candidate),
            ("intent.yaml", &intent),
            ("intended.json", &intended),
            ("mixed.json", &mixed),
        ])?;
        writeln!(
            Reporter,
            "Created the offline audience project in {folder}.\n  {bin} test {dir}\nExpect a failing case (exit 1). Add \"{audience}\" to Service.aud in {folder}/candidate.json and repeat the command."
        )?;
        writeln!(
            Reporter,
            "To check an intentional change, run\n  {bin} review {dir}/suite.yaml --before {dir}/baseline.json --after {dir}/intended.json --intent {dir}/intent.yaml"
        )?;
        Ok(())
    }
}
