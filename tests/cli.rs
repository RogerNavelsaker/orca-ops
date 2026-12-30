use std::process::Command;

fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_orca-ops"))
}

#[test]
fn existing_command_help_and_new_output_flags_are_available() {
    for args in [
        vec!["fan-out", "--help"],
        vec!["register", "--help"],
        vec!["cleanup", "--help"],
        vec!["--format", "toon", "cleanup", "--help"],
        vec!["--robot", "cleanup", "--help"],
    ] {
        assert!(command().args(args).output().unwrap().status.success());
    }
}

#[test]
fn completions_cover_existing_commands() {
    for shell in ["bash", "zsh", "fish", "nushell", "power-shell"] {
        let output = command().args(["completions", shell]).output().unwrap();
        assert!(
            output.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("fan-out") && text.contains("register") && text.contains("cleanup"));
    }
}

#[cfg(unix)]
#[test]
fn cleanup_preserves_original_json_and_supports_structured_modes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mock = dir.join("orca-ide");
    std::fs::write(
        &mock,
        "#!/bin/sh\nprintf '%s\\n' '{\"result\":{\"pending\":2}}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();
    let invoke = |args: &[&str]| command().env("PATH", &dir).args(args).output().unwrap();
    let legacy = invoke(&["--format", "table", "cleanup"]);
    assert!(legacy.status.success());
    assert_eq!(legacy.stdout, b"{\"result\":{\"pending\":2}}\n\n");
    let robot = invoke(&["--robot", "cleanup"]);
    let value: serde_json::Value = serde_json::from_slice(&robot.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(
        value["data"]["output"][0],
        "{\"result\":{\"pending\":2}}\n\n"
    );
    let toon = invoke(&["--format", "toon", "cleanup"]);
    assert!(
        String::from_utf8(toon.stdout)
            .unwrap()
            .starts_with("ok: true\n")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capabilities_supports_global_format_flags_and_returns_object() {
    for args in [
        vec!["capabilities", "--format", "json"],
        vec!["--format", "json", "capabilities"],
    ] {
        let output = command().args(&args).output().unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["ok"], true);
        assert!(value["data"]["commands"].is_array());
    }

    for args in [
        vec!["capabilities", "--format", "table"],
        vec!["--format", "table", "capabilities"],
    ] {
        let output = command().args(&args).output().unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("orca-ops"));
    }
}

#[cfg(unix)]
#[test]
fn fan_out_returns_nonzero_on_partial_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-fanout-err-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mock = dir.join("orca-ide");
    std::fs::write(&mock, "#!/bin/sh\necho 'mock failure' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = command()
        .env("PATH", &dir)
        .args([
            "--format",
            "json",
            "fan-out",
            "--repo",
            "/tmp/nonexistent-repo",
            "--name",
            "test-wt",
            "--spec-file",
            "/tmp/spec.md",
        ])
        .output()
        .unwrap();

    assert!(!output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn doctor_checks_orca_ide_and_workspace() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-doctor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mock = dir.join("orca-ide");
    std::fs::write(&mock, "#!/bin/sh\necho 'orca-ide 0.1.0'\n").unwrap();
    std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = command()
        .env("PATH", &dir)
        .args(["--format", "json", "doctor"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    if std::path::Path::new("/workspace").is_dir() {
        assert!(output.status.success());
        assert_eq!(value["ok"], true);
    } else {
        assert!(!output.status.success());
        assert_eq!(value["ok"], false);
    }

    let missing = command()
        .env("PATH", "")
        .args(["--format", "json", "doctor"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    let missing_val: serde_json::Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(missing_val["ok"], false);

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn piped_stdout_defaults_to_json_for_doctor_register_and_fan_out() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-piped-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mock = dir.join("orca-ide");
    std::fs::write(&mock, "#!/bin/sh\necho 'mock'\n").unwrap();
    std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();

    // doctor without --format or --robot
    let doc = command().env("PATH", &dir).args(["doctor"]).output().unwrap();
    let doc_val: serde_json::Value = serde_json::from_slice(&doc.stdout).unwrap();
    assert!(doc_val.get("ok").is_some());

    // register without --format or --robot
    let reg = command()
        .env("PATH", &dir)
        .args(["register", "--owner", "nonexistent-owner-xyz"])
        .output()
        .unwrap();
    let reg_val: serde_json::Value = serde_json::from_slice(&reg.stdout).unwrap();
    assert!(reg_val.get("ok").is_some());

    // fan-out without --format or --robot (failing mock)
    std::fs::write(&mock, "#!/bin/sh\necho 'boom' >&2\nexit 1\n").unwrap();
    let fan = command()
        .env("PATH", &dir)
        .args(["fan-out", "--repo", "/tmp/r", "--name", "n", "--spec-file", "/tmp/s"])
        .output()
        .unwrap();
    assert!(!fan.status.success());
    let fan_val: serde_json::Value = serde_json::from_slice(&fan.stdout).unwrap();
    assert_eq!(fan_val["ok"], false);

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn fan_out_propagates_direnv_nonzero_exit() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-direnv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let mock_orca = dir.join("orca-ide");
    std::fs::write(
        &mock_orca,
        "#!/bin/sh\nif [ \"$1\" = \"worktree\" ]; then echo '{\"result\":{\"worktree\":{\"id\":\"wt-1\",\"path\":\"/tmp/wt-1\"}}}'; elif [ \"$1\" = \"terminal\" ] && [ \"$2\" = \"list\" ]; then echo '{\"result\":{\"terminals\":[]}}'; else echo 'ok'; fi\n",
    )
    .unwrap();
    std::fs::set_permissions(&mock_orca, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mock_direnv = dir.join("direnv");
    std::fs::write(&mock_direnv, "#!/bin/sh\necho 'direnv denied' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&mock_direnv, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = command()
        .env("PATH", &dir)
        .args([
            "--format",
            "json",
            "fan-out",
            "--repo",
            "/tmp/repo",
            "--name",
            "wt-1",
            "--spec-file",
            "/tmp/spec.md",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(val["ok"], false);
    assert!(val["error"]["message"].as_str().unwrap().contains("direnv denied"));

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn multi_error_failure_envelope_and_quiet() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("orca-ops-multierr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mock = dir.join("orca-ide");
    std::fs::write(&mock, "#!/bin/sh\necho 'fail' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = command()
        .env("PATH", &dir)
        .args([
            "--format",
            "json",
            "fan-out",
            "--repo",
            "/tmp/repo-a",
            "--repo",
            "/tmp/repo-b",
            "--name",
            "wt",
            "--spec-file",
            "/tmp/spec.md",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(val["ok"], false);
    let msg = val["error"]["message"].as_str().unwrap();
    assert!(msg.contains("/tmp/repo-a") && msg.contains("/tmp/repo-b"), "got: {msg}");

    let quiet = command()
        .env("PATH", &dir)
        .args([
            "--quiet",
            "--format",
            "json",
            "fan-out",
            "--repo",
            "/tmp/repo-a",
            "--name",
            "wt",
            "--spec-file",
            "/tmp/spec.md",
        ])
        .output()
        .unwrap();
    assert!(!quiet.status.success());
    assert!(quiet.stdout.is_empty());

    std::fs::remove_dir_all(dir).unwrap();
}
