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
fn invalid_arguments_cannot_start_playback() {
    for args in [
        ["play", "extra"],
        ["watch", "3601"],
        ["watch", "0"],
        ["seek", "-1"],
    ] {
        let result = offline(&args);
        assert!(!result.status.success());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("desktop session"));
    }
}
