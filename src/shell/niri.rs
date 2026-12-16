//! Wayland activation may only request attention. Niri also allows applications
//! to target their own window explicitly, without changing compositor settings.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    process,
    time::Duration,
};

#[derive(Deserialize)]
struct Window {
    pid: Option<u32>,
    id: u64,
    is_floating: bool,
}
#[derive(Deserialize)]
struct Windows {
    #[serde(rename = "Windows")]
    windows: Vec<Window>,
}
fn ipc(request: serde_json::Value) -> Result<Vec<u8>> {
    let mut socket =
        UnixStream::connect(env::var_os("NIRI_SOCKET").context("Niri is unavailable")?)?;
    socket.set_read_timeout(Some(Duration::from_millis(350)))?;
    socket.set_write_timeout(Some(Duration::from_millis(350)))?;
    writeln!(socket, "{request}")?;
    let mut line = vec![];
    BufReader::new(socket)
        .take(2 * 1024 * 1024)
        .read_until(b'\n', &mut line)?;
    Ok(line)
}
fn own_window() -> Result<Window> {
    let response = serde_json::from_slice::<Result<Windows, String>>(&ipc(json!("Windows"))?)?
        .ok()
        .context("Window list unavailable")?;
    response
        .windows
        .into_iter()
        .find(|w| w.pid == Some(process::id()))
        .context("The controller window is unavailable")
}
fn action(name: &str, id: u64) -> Result<()> {
    let reply = ipc(json!({"Action":{(name):{"id":id}}}))?;
    ensure!(
        serde_json::from_slice::<serde_json::Value>(&reply)?
            .get("Ok")
            .is_some(),
        "Window action rejected"
    );
    Ok(())
}
pub fn focus() {
    if let Ok(window) = own_window() {
        let _ = action("FocusWindow", window.id);
    }
}
pub fn floating(enable: bool, previous_width: Option<i32>) -> bool {
    let Ok(window) = own_window() else {
        return false;
    };
    if window.is_floating == enable {
        return false;
    }
    let changed = action(
        if enable {
            "MoveWindowToFloating"
        } else {
            "MoveWindowToTiling"
        },
        window.id,
    )
    .is_ok();
    if changed
        && !enable
        && let Some(width) = previous_width
    {
        let _ =
            ipc(json!({"Action":{"SetWindowWidth":{"id":window.id,"change":{"SetFixed":width}}}}));
    }
    changed
}
