//! Opt-in graphics selection for a single launch on hybrid-GPU laptops.
use anyhow::{Result, ensure};
use std::{
    env,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

const PROFILE: [&str; 4] = [
    "VK_DRIVER_FILES",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "MALLOC_ARENA_MAX",
    "MALLOC_TRIM_THRESHOLD_",
];

pub fn with_driver(path: &str, args: &[String]) -> Result<()> {
    ensure!(
        Path::new(path).is_absolute() && !path.contains(':') && path.ends_with(".json"),
        "Expected an absolute path to one Vulkan ICD JSON file"
    );
    if !Path::new(path).is_file() {
        eprintln!("Vulkan driver manifest is missing. Using default GPU selection.");
        return Ok(());
    }
    // Re-exec before GPUI and glibc initialize. Never mutate a threaded process's environment.
    let mut cmd = Command::new(env::current_exe()?);
    cmd.args(args);
    for (key, value) in PROFILE.into_iter().zip([path, "", "4", "65536"]) {
        let original = format!("SPOTIFY_GPUI_OLD_{key}");
        if let Some(old) = env::var_os(key) {
            cmd.env(original, old);
        } else {
            cmd.env_remove(original);
        }
        cmd.env(key, value);
    }
    Err(cmd.env("SPOTIFY_GPUI_PROFILE", "1").exec().into())
}

pub fn external(name: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(name);
    if env::var_os("SPOTIFY_GPUI_PROFILE").is_some() {
        cmd.env_remove("SPOTIFY_GPUI_PROFILE");
        for key in PROFILE {
            let original = format!("SPOTIFY_GPUI_OLD_{key}");
            cmd.env_remove(&original);
            if let Some(old) = env::var_os(original) {
                cmd.env(key, old);
            } else {
                cmd.env_remove(key);
            }
        }
    }
    cmd
}

fn automatic_graphics() -> Option<Command> {
    env::var_os("SPOTIFY_GPUI_PROFILE")?;
    // with_driver consumed the flag. Restoring the original environment also
    // removes the profile marker, so a failed automatic launch cannot loop.
    let mut retry = external(env::current_exe().ok()?);
    retry.args(env::args_os().skip(1));
    Some(retry)
}

pub fn window_failed(error: impl std::fmt::Display) -> ! {
    eprintln!("Could not open window: {error}");
    if let Some(mut retry) = automatic_graphics() {
        eprintln!("Retrying with automatic GPU selection.");
        eprintln!("Could not restart spotify-gpui: {}", retry.exec());
    }
    std::process::exit(1)
}

pub fn spotify(uri: Option<&str>) -> bool {
    if uri.is_some_and(|s| crate::catalog::Kind::from_uri(s).is_none()) {
        return false;
    }
    let launch = |name, args: &[&str]| {
        external(name)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if let Some(uri) = uri
        && launch("xdg-open", &[uri])
    {
        return true;
    }
    for app in ["spotify_spotify", "spotify"] {
        let mut args = vec![app];
        args.extend(uri);
        if launch("gtk-launch", &args) {
            return true;
        }
    }
    if uri.is_none() && launch("xdg-open", &["spotify:"]) {
        return true;
    }
    let Ok(mut child) = external("spotify")
        .args(uri)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

pub fn open_url(url: &str) {
    let mut command = external("xdg-open");
    command.arg(url);
    std::thread::spawn(move || {
        if !command.status().is_ok_and(|status| status.success()) {
            eprintln!("Could not open the requested link in your browser.");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_handoff_rejects_non_spotify_arguments() {
        for value in [
            "file:///private",
            "--version",
            "spotify:track:invalid",
            "https://example.net",
        ] {
            assert!(!spotify(Some(value)));
        }
    }

    #[test]
    fn graphics_profile_does_not_reach_external_apps() {
        if env::var_os("SPOTIFY_GPUI_TEST_PROFILE").is_none() {
            let status = Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "launch::tests::graphics_profile_does_not_reach_external_apps",
                ])
                .env("SPOTIFY_GPUI_TEST_PROFILE", "1")
                .env("SPOTIFY_GPUI_PROFILE", "1")
                .env("SPOTIFY_GPUI_OLD_VK_DRIVER_FILES", "original.json")
                .env_remove("SPOTIFY_GPUI_OLD_MALLOC_ARENA_MAX")
                .env("VK_DRIVER_FILES", "temporary.json")
                .env("MALLOC_ARENA_MAX", "4")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let command = external("xdg-open");
        let get = |key: &str| command.get_envs().find(|(k, _)| *k == key).unwrap().1;
        assert_eq!(get("VK_DRIVER_FILES"), Some("original.json".as_ref()));
        for key in [
            "MALLOC_ARENA_MAX",
            "SPOTIFY_GPUI_PROFILE",
            "SPOTIFY_GPUI_OLD_VK_DRIVER_FILES",
        ] {
            assert!(get(key).is_none());
        }
        assert!(command.get_args().next().is_none());
        let retry = automatic_graphics().expect("active profile can retry");
        assert_eq!(retry.get_program(), env::current_exe().unwrap());
        assert!(retry.get_args().eq(env::args_os().skip(1)));
        assert!(retry.get_envs().eq(command.get_envs()));
    }

    #[test]
    fn automatic_graphics_failure_has_no_further_retry() {
        if env::var_os("SPOTIFY_GPUI_PROFILE").is_none() {
            assert!(automatic_graphics().is_none());
        } else {
            assert!(
                Command::new(env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "launch::tests::automatic_graphics_failure_has_no_further_retry"
                    ])
                    .env_remove("SPOTIFY_GPUI_PROFILE")
                    .status()
                    .unwrap()
                    .success()
            );
        }
    }
}
