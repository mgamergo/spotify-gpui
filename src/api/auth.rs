use crate::connect::{self, REDIRECT, TOKEN};
use anyhow::{Context, Result, ensure};
use keyring::Entry;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const SCOPE: &str = concat!(
    "user-read-playback-state user-modify-playback-state user-read-currently-playing ",
    "user-library-read user-library-modify user-read-recently-played user-follow-read ",
    "playlist-read-private playlist-read-collaborative playlist-modify-private ",
    "playlist-modify-public ugc-image-upload user-read-private"
);

#[derive(Serialize, Deserialize)]
pub(super) struct Credentials {
    client_id: String,
    refresh_token: String,
}

impl Credentials {
    fn entry() -> Result<Entry> {
        Entry::new("spotify-gpui", "spotify-web-api").context("Desktop keyring unavailable")
    }
    pub fn restore() -> Result<Option<Self>> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(Some(
                serde_json::from_str(&secret).context("Invalid keyring record")?,
            )),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => anyhow::bail!("Unlock your desktop keyring to restore Spotify"),
        }
    }
    pub fn forget() -> Result<()> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => anyhow::bail!(
                "Could not remove sign-in from the desktop keyring. Unlock it and try again."
            ),
        }
    }
    fn persist(&self) -> Result<()> {
        Self::entry()?
            .set_password(&serde_json::to_string(self)?)
            .context("Could not save to desktop keyring")
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub(super) struct Auth {
    credentials: Credentials,
    token: String,
    expires: Instant,
    pub saved: bool,
}

impl Auth {
    pub fn sign_in(client: &Client, id: String, cancel: &AtomicBool) -> Result<Self> {
        let (code, verifier) = connect::authorize(&id, SCOPE, cancel)?;
        let tokens = client
            .post(TOKEN)
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", id.as_str()),
                ("code", code.as_str()),
                ("code_verifier", verifier.as_str()),
                ("redirect_uri", REDIRECT),
            ])
            .send()
            .context("Could not reach Spotify")?
            .error_for_status()
            .context("Spotify rejected sign-in. Check your client ID and redirect URI.")?
            .json::<Tokens>()
            .context("Invalid sign-in response")?;
        let mut auth = Self::from_credentials(Credentials {
            client_id: id,
            refresh_token: String::new(),
        });
        auth.saved = false;
        auth.apply(tokens)?;
        Ok(auth)
    }

    pub fn from_credentials(credentials: Credentials) -> Self {
        Self {
            credentials,
            token: String::new(),
            expires: Instant::now(),
            saved: true,
        }
    }
    fn apply(&mut self, mut tokens: Tokens) -> Result<()> {
        ensure!(
            !tokens.access_token.is_empty(),
            "Invalid authorization response"
        );
        if let Some(next) = tokens.refresh_token.take().filter(|t| !t.is_empty()) {
            self.credentials.refresh_token = next;
            self.saved = false;
        }
        self.expires = Instant::now() + Duration::from_secs(tokens.expires_in.saturating_sub(60));
        self.token = tokens.access_token;
        Ok(())
    }
    pub fn save(&mut self) {
        if !self.saved && !self.credentials.refresh_token.is_empty() {
            self.saved = self.credentials.persist().is_ok();
        }
    }
    pub fn invalidate(&mut self) {
        self.expires = Instant::now();
    }
    pub fn bearer(&mut self, client: &Client) -> Result<&str> {
        if self.expires <= Instant::now() {
            ensure!(
                !self.credentials.refresh_token.is_empty(),
                "Sign in again to renew Spotify access"
            );
            let response = client
                .post(TOKEN)
                .form(&[
                    ("grant_type", "refresh_token"),
                    ("client_id", &self.credentials.client_id),
                    ("refresh_token", &self.credentials.refresh_token),
                ])
                .send()
                .context("Spotify is offline")?
                .error_for_status()
                .context("Spotify access expired. Sign in again.")?;
            self.apply(response.json().context("Invalid renewal response")?)?;
            self.save();
        }
        Ok(&self.token)
    }
}

#[cfg(test)]
impl Auth {
    pub fn fixture() -> Self {
        Self {
            credentials: Credentials {
                client_id: String::new(),
                refresh_token: String::new(),
            },
            token: "fixture".to_owned(),
            expires: Instant::now() + Duration::from_secs(60),
            saved: true,
        }
    }
}
