use clap::{Args as ClapArgs, CommandFactory, FromArgMatches, Parser, Subcommand};
use rhizome::capabilities::{from_clap, format_capabilities};
use rhizome::completions::{CompletionShell, generate_completions};
use rhizome::output::{Envelope, OutputArgs, OutputMode};
use rhizome::ui::{DiagnosticLevel, Style, diagnostic};
use std::process::{Command, ExitCode};

#[derive(Parser, Debug)]
#[command(
    name = "orca-ops",
    version,
    about = "Batch fan-out and cleanup companion for orca-ide."
)]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create worktrees, close initial shells, and start workers across multiple repos.
    FanOut(FanOutArgs),
    /// Register /workspace/<owner>/<repo>/main in Orca with external-worktree-visibility=inherit.
    Register(RegisterArgs),
    /// Show pending Orca workspace cleanup report.
    Cleanup,
    /// Check orca-ide availability and /workspace readability.
    Doctor,
    /// Generate shell completions.
    Completions { shell: CompletionShell },
    /// Print machine-readable CLI capabilities.
    Capabilities,
}

#[derive(ClapArgs, Debug)]
struct RegisterArgs {
    /// Filter by owner (repeatable).
    #[arg(short, long = "owner")]
    owners: Vec<String>,
}

#[derive(ClapArgs, Debug)]
struct FanOutArgs {
    /// Target repo paths (e.g. /workspace/RogerNavelsaker/foo/main).
    #[arg(long = "repo", required = true)]
    repos: Vec<String>,
    /// Worktree name slug.
    #[arg(long)]
    name: String,
    /// Spec file path for the worker.
    #[arg(long)]
    spec_file: String,
    /// Agent name (optional; defaults to Orca's configured default agent).
    #[arg(long)]
    agent: Option<String>,
}

fn run_orca(args: &[&str]) -> Result<String, String> {
    let out = Command::new("orca-ide")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn worktree_details(raw: &str, fallback_name: &str) -> (String, Option<String>) {
    let value = serde_json::from_str::<serde_json::Value>(raw).unwrap_or_default();
    let wt = value.get("result").unwrap_or(&value).get("worktree").unwrap_or(value.get("worktree").unwrap_or(&value));
    let selector = wt.get("id").and_then(|v| v.as_str())
        .or_else(|| wt.get("selector").and_then(|v| v.as_str()))
        .map(|s| format!("id:{s}"))
        .unwrap_or_else(|| format!("name:{fallback_name}"));
    let path = wt.get("path").and_then(|v| v.as_str()).map(str::to_owned);
    (selector, path)
}

fn terminal_handles(raw: &str) -> Vec<String> {
    let value = serde_json::from_str::<serde_json::Value>(raw).unwrap_or_default();
    let terminals = value.get("result").and_then(|v| v.get("terminals"))
        .or_else(|| value.get("terminals")).or_else(|| value.get("result")).unwrap_or(&value);
    terminals.as_array().into_iter().flatten().filter_map(|t| {
        t.get("handle").or_else(|| t.get("id")).and_then(|v| v.as_str()).map(str::to_owned)
    }).collect()
}

fn parse_cli() -> Cli {
    let cmd = Cli::command()
        .mut_arg("robot", |a| a.global(true))
        .mut_arg("format", |a| a.global(true))
        .mut_arg("quiet", |a| a.global(true));
    let matches = match cmd.try_get_matches() {
        Ok(m) => m,
        Err(e) => {
            use clap::error::ErrorKind;
            use std::io::IsTerminal;
            if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                e.exit();
            }
            let args: Vec<String> = std::env::args().collect();
            let is_machine = args.iter().any(|a| a == "--robot" || a == "--format" || a.starts_with("--format="))
                || !std::io::stdout().is_terminal();
            if is_machine {
                let mode = if args.iter().any(|a| a == "toon") {
                    OutputMode::Toon
                } else {
                    OutputMode::Json
                };
                let quiet = args.iter().any(|a| a == "--quiet" || a == "-q");
                let _ = rhizome::output::emit_failure(
                    mode,
                    rhizome::output::ErrorCode::Usage,
                    &e.to_string(),
                    quiet,
                );
                std::process::exit(2);
            }
            e.exit();
        }
    };
    Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
}

fn main() -> ExitCode {
    let cli = parse_cli();
    let mode = cli.output.resolve();
    let mut output = Vec::new();
    let mut errors = Vec::new();
    let code = match cli.command {
        Commands::FanOut(args) => {
            for repo in &args.repos {
                let repo_sel = format!("path:{repo}");
                let create_args = ["worktree", "create", "--no-parent", "--name", &args.name, "--repo", &repo_sel, "--base-branch", "origin/main", "--json"];
                let (wt_sel, wt_path) = match run_orca(&create_args) {
                    Ok(raw) => worktree_details(&raw, &args.name),
                    Err(e) => {
                        errors.push(format!("error creating worktree for {repo}: {e}"));
                        continue;
                    }
                };
                match run_orca(&["terminal", "list", "--worktree", &wt_sel, "--json"]) {
                    Ok(raw) => {
                        if let Some(path) = wt_path.as_deref() {
                            match Command::new("direnv").args(["allow", path]).output() {
                                Ok(out) if !out.status.success() => {
                                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                                    let detail = if stderr.is_empty() {
                                        out.status.to_string()
                                    } else {
                                        stderr
                                    };
                                    errors.push(format!("error allowing direnv for {path}: {detail}"));
                                }
                                Err(e) => errors.push(format!("error allowing direnv for {path}: {e}")),
                                _ => {}
                            }
                        }
                        for handle in terminal_handles(&raw) {
                            if let Err(e) = run_orca(&["terminal", "close", "--terminal", &handle]) {
                                errors.push(format!("error closing terminal {handle}: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        errors.push(format!("error listing terminals for {wt_sel}: {e}"));
                        continue;
                    }
                }
                let mut ws_args = vec!["orchestration", "worker-start", "--worktree", &wt_sel, "--spec-file", &args.spec_file];
                if let Some(ref agent) = args.agent {
                    ws_args.push("--agent");
                    ws_args.push(agent);
                }
                match run_orca(&ws_args) {
                    Ok(out) => output.push(out),
                    Err(e) => errors.push(format!("error starting worker for {repo}: {e}")),
                }
            }
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Commands::Register(args) => {
            let Ok(owners) = std::fs::read_dir("/workspace") else {
                if mode != OutputMode::Table {
                    let _ = rhizome::output::emit_failure(
                        mode,
                        rhizome::output::ErrorCode::NotFound,
                        "/workspace not readable",
                        cli.output.quiet,
                    );
                } else {
                    eprintln!(
                        "{}",
                        diagnostic(
                            DiagnosticLevel::Error,
                            "/workspace not readable",
                            Style::for_stderr()
                        )
                    );
                }
                return ExitCode::from(1);
            };
            for o in owners.flatten() {
                let oname = o.file_name().to_string_lossy().into_owned();
                if !o.path().is_dir()
                    || oname.starts_with('.')
                    || (!args.owners.is_empty() && !args.owners.contains(&oname))
                {
                    continue;
                }
                let Ok(repos) = std::fs::read_dir(o.path()) else {
                    continue;
                };
                for r in repos.flatten() {
                    let main_dir = r.path().join("main");
                    if main_dir.join(".git").exists() {
                        let p = main_dir.to_string_lossy().into_owned();
                        let wt_base = r.path().to_string_lossy().into_owned();
                        let repo_name = r.file_name().to_string_lossy().into_owned();
                        let sel = format!("path:{p}");
                        if let Err(e) = run_orca(&["repo", "add", "--path", &p])
                            && !e.to_lowercase().contains("already")
                        {
                            errors.push(format!("error adding repo {p}: {e}"));
                        }
                        match run_orca(&[
                            "repo",
                            "set",
                            "--repo",
                            &sel,
                            "--external-worktree-visibility",
                            "inherit",
                            "--json",
                        ]) {
                            Ok(raw) => {
                                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                                    && let Some(setup_id) = val["result"]["repo"]["id"].as_str()
                                {
                                    if let Err(e) = run_orca(&[
                                        "project",
                                        "setup-update",
                                        "--setup",
                                        setup_id,
                                        "--display-name",
                                        &repo_name,
                                        "--worktree-base-path",
                                        &wt_base,
                                        "--json",
                                    ]) {
                                        errors.push(format!("error updating project setup for {p}: {e}"));
                                    }
                                }
                                output.push(format!("registered {p} (display-name={repo_name}, worktree-base-path={wt_base}, external-worktree-visibility=inherit)\n"));
                            }
                            Err(e) => errors.push(format!("error configuring {p}: {e}")),
                        }
                    }
                }
            }
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Commands::Cleanup => match run_orca(&["workspace", "cleanup", "report", "--json"]) {
            Ok(out) => {
                output.push(format!("{out}\n"));
                ExitCode::SUCCESS
            }
            Err(e) => {
                errors.push(format!("error: {e}"));
                ExitCode::from(1)
            }
        },
        Commands::Doctor => {
            match run_orca(&["--version"]) {
                Ok(_) => output.push("orca-ide: available\n".into()),
                Err(e) => errors.push(format!("error: orca-ide not available: {e}")),
            }
            match std::fs::read_dir("/workspace") {
                Ok(_) => output.push("/workspace: readable\n".into()),
                Err(e) => errors.push(format!("error: /workspace not readable: {e}")),
            }
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Commands::Completions { shell } => {
            generate_completions(&mut Cli::command(), shell, &mut std::io::stdout());
            return ExitCode::SUCCESS;
        }
        Commands::Capabilities => {
            let caps = from_clap("orca-ops", &Cli::command());
            println!(
                "{}",
                format_capabilities(&caps, mode).expect("capabilities serialize")
            );
            return ExitCode::SUCCESS;
        }
    };
    if mode != OutputMode::Table {
        if code == ExitCode::SUCCESS {
            if !cli.output.quiet {
                let data = serde_json::json!({"output": output, "errors": errors});
                println!("{}", Envelope::success(data).serialize(mode).expect("output serializes"));
            }
        } else {
            let message = if errors.is_empty() {
                "command failed".to_owned()
            } else {
                errors.join("; ")
            };
            let _ = rhizome::output::emit_failure(
                mode,
                rhizome::output::ErrorCode::CommandFailed,
                &message,
                cli.output.quiet,
            );
        }
    } else {
        if !cli.output.quiet {
            for item in output {
                print!("{item}");
            }
        }
        for error in errors {
            if let Some(message) = error.strip_prefix("error: ") {
                eprintln!(
                    "{}",
                    diagnostic(DiagnosticLevel::Error, message, Style::for_stderr())
                );
            } else {
                eprintln!("{error}");
            }
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::{terminal_handles, worktree_details};

    #[test]
    fn parses_created_worktree_details() {
        let raw = r#"{"result":{"worktree":{"id":"wt-123","path":"/tmp/wt"}}}"#;
        assert_eq!(worktree_details(raw, "task"), ("id:wt-123".into(), Some("/tmp/wt".into())));
    }

    #[test]
    fn falls_back_to_name_for_unrecognized_create_json() {
        assert_eq!(worktree_details("{}", "task").0, "name:task");
    }

    #[test]
    fn parses_terminal_handles() {
        let raw = r#"{"result":{"terminals":[{"handle":"term-a"},{"id":"term-b"}]}}"#;
        assert_eq!(terminal_handles(raw), vec!["term-a", "term-b"]);
    }
}
