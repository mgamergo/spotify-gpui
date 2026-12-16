//! PKCE browser sign-in and the Phase 0 read-only CLI check.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{StatusCode, Url, blocking::Client, redirect::Policy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{self, Stdio},
    thread,
    time::{Duration, Instant},
};

const SCOPE: &str = "user-read-playback-state";
pub const REDIRECT: &str = "http://127.0.0.1:43821/callback";
pub const TOKEN: &str = "https://accounts.spotify.com/api/token";
const DEVICES: &str = "https://api.spotify.com/v1/me/player/devices";
const PLAYBACK: &str = "https://api.spotify.com/v1/me/player";

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("OS randomness unavailable"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn authorization_url(client_id: &str, state: &str, verifier: &str, scope: &str) -> Result<Url> {
    let mut url = Url::parse("https://accounts.spotify.com/authorize")?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    url.query_pairs_mut().extend_pairs([
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        ("state", state),
        ("scope", scope),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
    ]);
    Ok(url)
}

enum Callback {
    Ignore,
    Denied,
    Code(String),
}

fn parse_callback(line: &str, expected: &str) -> Callback {
    let Some(query) = line
        .strip_prefix("GET /callback?")
        .and_then(|s| s.split_once(" HTTP/1."))
        .map(|v| v.0)
    else {
        return Callback::Ignore;
    };
    let Ok(url) = Url::parse(&format!("{REDIRECT}?{query}")) else {
        return Callback::Ignore;
    };
    let mut state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "state" if state.is_none() => state = Some(value),
            "code" if code.is_none() => code = Some(value),
            "state" | "code" => return Callback::Ignore,
            "error" => denied = true,
            _ => (),
        }
    }
    if state.as_deref() != Some(expected) {
        return Callback::Ignore;
    }
    match code {
        Some(value) if !denied && !value.is_empty() => Callback::Code(value.into_owned()),
        _ => Callback::Denied,
    }
}

fn receive(
    listener: TcpListener,
    state: &str,
    timeout: Duration,
    mut launcher: Option<process::Child>,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        ensure!(
            !cancelled.load(std::sync::atomic::Ordering::Relaxed),
            "Authorization cancelled"
        );
        if let Some(child) = launcher.as_mut()
            && let Some(status) = child.try_wait()?
        {
            ensure!(status.success(), "Browser launcher failed ({status})");
            launcher = None;
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        if BufReader::new(&stream)
            .take(8192)
            .read_line(&mut line)
            .is_err()
            || !line.ends_with('\n')
        {
            continue;
        }
        let result = parse_callback(&line, state);
        let (status, message) = match result {
            Callback::Ignore => ("400 Bad Request", "Invalid callback."),
            Callback::Denied => ("403 Forbidden", "Authorization declined."),
            Callback::Code(_) => (
                "200 OK",
                "Return to spotify-gpui to finish connecting. You can close this tab.",
            ),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{message}"
        );
        match result {
            Callback::Code(code) => return Ok(code),
            Callback::Denied => bail!("Authorization declined"),
            Callback::Ignore => (),
        }
    }
    bail!("Timed out waiting for browser authorization")
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}
#[derive(Deserialize)]
struct Devices {
    devices: Vec<Device>,
}
#[derive(Deserialize)]
struct Device {
    is_active: bool,
    is_restricted: bool,
}
#[derive(Deserialize)]
struct Playback {
    is_playing: bool,
}

struct Summary {
    devices: usize,
    active: usize,
    restricted: usize,
    playing: Option<bool>,
}

fn inspect(
    client: &Client,
    token_url: &str,
    devices_url: &str,
    playback_url: &str,
    id: &str,
    code: &str,
    verifier: &str,
) -> Result<Summary> {
    let token: Token = client
        .post(token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("client_id", id),
            ("code_verifier", verifier),
        ])
        .send()?
        .error_for_status()?
        .json()?;
    let devices: Devices = client
        .get(devices_url)
        .bearer_auth(&token.access_token)
        .send()?
        .error_for_status()?
        .json()?;
    let playback = client
        .get(playback_url)
        .bearer_auth(&token.access_token)
        .send()?
        .error_for_status()?;
    let playing = match playback.status() {
        StatusCode::NO_CONTENT => None,
        StatusCode::OK => Some(playback.json::<Playback>()?.is_playing),
        _ => bail!("Unexpected playback status"),
    };
    Ok(Summary {
        devices: devices.devices.len(),
        active: devices.devices.iter().filter(|d| d.is_active).count(),
        restricted: devices.devices.iter().filter(|d| d.is_restricted).count(),
        playing,
    })
}

pub fn authorize(
    client_id: &str,
    scope: &str,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<(String, String)> {
    ensure!(
        client_id.len() == 32 && client_id.bytes().all(|c| c.is_ascii_hexdigit()),
        "Expected a Spotify client ID"
    );
    let listener =
        TcpListener::bind("127.0.0.1:43821").context("Loopback callback port unavailable")?;
    let state = nonce()?;
    let verifier = nonce()?;
    let url = authorization_url(client_id, &state, &verifier, scope)?;
    let browser = crate::launch::external("xdg-open")
        .arg(url.as_str())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // xdg-open can exec the user's browser. Never kill it when authorization ends.
    let code = receive(
        listener,
        &state,
        Duration::from_secs(180),
        Some(browser),
        cancelled,
    )?;
    Ok((code, verifier))
}

pub fn probe() -> Result<()> {
    let client_id = env::var("SPOTIFY_CLIENT_ID")
        .context("Set SPOTIFY_CLIENT_ID to your own app's public client ID")?;
    println!("Authorize read-only playback access in the browser. Waiting up to three minutes.");
    let (code, verifier) = authorize(
        &client_id,
        SCOPE,
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(Policy::none())
        .build()?;
    let summary = inspect(
        &client, TOKEN, DEVICES, PLAYBACK, &client_id, &code, &verifier,
    )?;
    let playback = match summary.playing {
        Some(true) => "playing",
        Some(false) => "paused",
        None => "none",
    };
    println!(
        "backend=connect-readonly standalone=false devices={} active={} restricted={} playback={playback}",
        summary.devices, summary.active, summary.restricted
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7636_challenge_and_minimal_permissions() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let url = authorization_url("app", "state", verifier, SCOPE).unwrap();
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(
            params["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(params["scope"], "user-read-playback-state");
        assert_eq!(params["redirect_uri"], REDIRECT);
        assert!(!url.as_str().contains(verifier));
        assert_ne!(nonce().unwrap(), nonce().unwrap());
    }

    #[test]
    fn reject_unrelated_and_ambiguous_callbacks() {
        for target in [
            "/other?state=s&code=x",
            "/callback?code=x",
            "/callback?state=no&code=x",
            "/callback?state=s&state=t&code=x",
            "/callback?state=s&code=x&code=y",
        ] {
            assert!(matches!(
                parse_callback(&format!("GET {target} HTTP/1.1\r\n"), "s"),
                Callback::Ignore
            ));
        }
        assert!(matches!(
            parse_callback("GET /callback?state=s&error=access_denied HTTP/1.1", "s"),
            Callback::Denied
        ));
    }

    #[test]
    fn failed_browser_does_not_wait_for_callback() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let child = process::Command::new("false").spawn().unwrap();
        let err = receive(
            listener,
            "test",
            Duration::from_secs(2),
            Some(child),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Browser launcher failed"));
    }

    #[test]
    fn loopback_accepts_only_matching_state() {
        use std::net::TcpStream;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let browser = thread::spawn(move || {
            for (state, expected) in [("bad", "400"), ("ok", "200")] {
                let mut stream = TcpStream::connect(addr).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                write!(
                    stream,
                    "GET /callback?state={state}&code=a%2Bb HTTP/1.1\r\nHost: {addr}\r\n\r\n"
                )
                .unwrap();
                let mut response = String::new();
                stream.read_to_string(&mut response).unwrap();
                assert!(response.starts_with(&format!("HTTP/1.1 {expected}")));
                assert!(!response.contains("a+b"));
            }
        });
        assert_eq!(
            receive(
                listener,
                "ok",
                Duration::from_secs(4),
                None,
                &std::sync::atomic::AtomicBool::new(false)
            )
            .unwrap(),
            "a+b"
        );
        browser.join().unwrap();
    }

    fn mock_session(status: &'static str, body: &'static str) -> Summary {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for (request, expected, reply) in [
                (
                    "POST /token ",
                    "200 OK",
                    r#"{"access_token":"dummy","refresh_token":"unused"}"#,
                ),
                (
                    "GET /devices ",
                    "200 OK",
                    r#"{"devices":[{"is_active":true,"is_restricted":false},{"is_active":false,"is_restricted":true}]}"#,
                ),
                ("GET /playback ", status, body),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut lines = (&mut reader).lines().map(Result::unwrap);
                assert!(lines.next().unwrap().starts_with(request));
                let headers: Vec<_> = lines
                    .take_while(|line| !line.is_empty())
                    .map(|s| s.to_ascii_lowercase())
                    .collect();
                if request.starts_with("POST") {
                    let length = headers
                        .iter()
                        .find_map(|h| h.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    let mut form = vec![0; length];
                    reader.read_exact(&mut form).unwrap();
                    let form = String::from_utf8(form).unwrap();
                    assert!(form.contains("code_verifier=verifier"));
                    assert!(!form.contains("client_secret"));
                } else {
                    assert!(headers.iter().any(|h| h == "authorization: bearer dummy"));
                }
                write!(
                    stream,
                    "HTTP/1.1 {expected}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let res = inspect(
            &client,
            &format!("{base}/token"),
            &format!("{base}/devices"),
            &format!("{base}/playback"),
            "id",
            "code",
            "verifier",
        )
        .unwrap();
        server.join().unwrap();
        res
    }

    #[test]
    fn connect_read_only_with_and_without_active_playback() {
        let result = mock_session("200 OK", r#"{"is_playing":true}"#);
        assert_eq!(
            (
                result.devices,
                result.active,
                result.restricted,
                result.playing
            ),
            (2, 1, 1, Some(true))
        );
        assert_eq!(mock_session("204 No Content", "").playing, None);
    }
}
