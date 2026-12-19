use clap::{Args as ClapArgs, Parser, Subcommand};
use std::process::{Command, ExitCode};

#[derive(Parser, Debug)]
#[command(name = "orca-ops", version, about = "Batch fan-out and cleanup companion for orca-ide.")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create worktrees, close initial shells, and start workers across multiple repos.
    FanOut(FanOutArgs),
    /// Register /workspace/<owner>/<repo>/main in Orca with external-worktree-visibility=show.
    Register(RegisterArgs),
    /// Show pending Orca workspace cleanup report.
    Cleanup,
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
    let out = Command::new("orca-ide").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::FanOut(args) => {
            for repo in &args.repos {
                let repo_sel = format!("path:{repo}");
                if let Err(e) = run_orca(&["worktree", "create", "--no-parent", "--name", &args.name, "--repo", &repo_sel, "--base-branch", "origin/main"]) {
                    eprintln!("error creating worktree for {repo}: {e}");
                    continue;
                }
                let wt_sel = format!("name:{}", args.name);
                if let Ok(raw) = run_orca(&["terminal", "list", "--worktree", &wt_sel, "--json"]) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(wt_path) = val["result"]["terminals"][0]["worktreePath"].as_str() {
                            let _ = Command::new("direnv").args(["allow", wt_path]).output();
                        }
                        if let Some(handle) = val["result"]["terminals"][0]["handle"].as_str() {
                            let _ = run_orca(&["terminal", "close", "--terminal", handle]);
                        }
                    }
                }
                let mut ws_args = vec!["orchestration", "worker-start", "--worktree", &wt_sel, "--spec-file", &args.spec_file];
                if let Some(ref agent) = args.agent {
                    ws_args.push("--agent");
                    ws_args.push(agent);
                }
                match run_orca(&ws_args) {
                    Ok(out) => print!("{out}"),
                    Err(e) => eprintln!("error starting worker for {repo}: {e}"),
                }
            }
            ExitCode::SUCCESS
        }
        Commands::Register(args) => {
            let Ok(owners) = std::fs::read_dir("/workspace") else {
                eprintln!("error: /workspace not readable");
                return ExitCode::from(1);
            };
            for o in owners.flatten() {
                let oname = o.file_name().to_string_lossy().into_owned();
                if !o.path().is_dir() || oname.starts_with('.') || (!args.owners.is_empty() && !args.owners.contains(&oname)) {
                    continue;
                }
                let Ok(repos) = std::fs::read_dir(o.path()) else { continue };
                for r in repos.flatten() {
                    let main_dir = r.path().join("main");
                    if main_dir.join(".git").exists() {
                        let p = main_dir.to_string_lossy().into_owned();
                        let wt_base = r.path().to_string_lossy().into_owned();
                        let repo_name = r.file_name().to_string_lossy().into_owned();
                        let sel = format!("path:{p}");
                        let _ = run_orca(&["repo", "add", "--path", &p]);
                        match run_orca(&["repo", "set", "--repo", &sel, "--external-worktree-visibility", "inherit", "--json"]) {
                            Ok(raw) => {
                                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                                    if let Some(setup_id) = val["result"]["repo"]["id"].as_str() {
                                        let _ = run_orca(&["project", "setup-update", "--setup", setup_id, "--display-name", &repo_name, "--worktree-base-path", &wt_base, "--json"]);
                                    }
                                }
                                println!("registered {p} (display-name={repo_name}, worktree-base-path={wt_base}, external-worktree-visibility=inherit)");
                            }
                            Err(e) => eprintln!("error configuring {p}: {e}"),
                        }
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Commands::Cleanup => match run_orca(&["workspace", "cleanup", "report", "--json"]) {
            Ok(out) => {
                println!("{out}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        },
    }
}
