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
    let legacy = invoke(&["cleanup"]);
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
