# orca-ops

Batch fan-out and cleanup companion for `orca-ide`.

## Commands

- `orca-ops fan-out --repo <PATH>... --name <SLUG> --spec-file <PATH> [--agent <AGENT>]`
  Create worktrees, allow `direnv`, close initial shells, and start workers across multiple repos.
- `orca-ops register [--owner <OWNER>...]`
  Register `/workspace/<owner>/<repo>/main` in Orca with `external-worktree-visibility=inherit`.
- `orca-ops cleanup`
  Show pending Orca workspace cleanup report.
- `orca-ops doctor`
  Check `orca-ide` availability and `/workspace` readability.
- `orca-ops completions <SHELL>`
  Generate shell completions (`bash`, `zsh`, `fish`, `nushell`, `power-shell`).
- `orca-ops capabilities`
  Print machine-readable CLI capabilities.

## Output Formats

Global flags work with all subcommands:

- `--format table|json|toon` (defaults to `table`)
- `--robot` (shorthand for structured JSON output)
- `--quiet` (suppress standard output)
