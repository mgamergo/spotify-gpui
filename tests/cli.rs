use std::process::Command;

fn offline(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_spotify-gpui"))
        .args(args)
        .env_remove("SPOTIFY_CLIENT_ID")
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
        .output()
        .unwrap()
}

#[test]
fn no_implicit_login_or_network_on_first_launch() {
    assert!(offline(&["--help"]).status.success());
    let result = offline(&["connect"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("SPOTIFY_CLIENT_ID"));
    let result = offline(&["status"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("No desktop session bus"));
}

#[test]
fn audio_diagnostics_still_report_desktop_state_without_linux_audio_tools() {
    let output = Command::new(env!("CARGO_BIN_EXE_spotify-gpui"))
        .arg("audio-status")
        .env("PATH", "")
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("linux_output_unavailable="));
    assert!(report.contains("spotify_desktop=false"));
    assert!(report.contains("connect=saved_session_unavailable"));
}

#[test]
fn audio_diagnostics_cannot_fall_back_to_a_configured_server() {
    let output = Command::new(env!("CARGO_BIN_EXE_spotify-gpui"))
        .arg("audio-status")
        .env_remove("XDG_RUNTIME_DIR")
        .env("PULSE_SERVER", "unix:/dev/null")
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("linux_output_unavailable=Local audio unavailable"));
    assert!(!report.contains("spotify_desktop_output="));
}

#[test]
fn invalid_arguments_cannot_start_playback() {
    for args in [
        ["play", "extra"],
        ["audio-status", "extra"],
        ["watch", "3601"],
        ["watch", "0"],
        ["seek", "-1"],
    ] {
        let result = offline(&args);
        assert!(!result.status.success());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("desktop session"));
    }
}

#[test]
fn launcher_options_are_limited_to_windowed_modes() {
    let output = offline(&["--version"]);
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
    for args in [
        &["--demo", "unknown"][..],
        &["--vulkan-icd", "relative.json", "ui"],
        &["--vulkan-icd", "/example.json", "play"],
        &["--vulkan-icd", "/example.json", "--demo", "unknown"],
    ] {
        let output = offline(args);
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("desktop session"));
    }
}
