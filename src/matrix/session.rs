use std::net::IpAddr;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail, ensure};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::authentication::oauth::OAuthSession;
use matrix_sdk::encryption::{BackupDownloadStrategy, EncryptionSettings};
use matrix_sdk::reqwest::Url;
use matrix_sdk::{AuthSession, Client, ThreadingSupport};
use serde::{Deserialize, Serialize};

use crate::flavor;

const SESSION: &str = "session";
const STORE_KEY: &str = "store-key";

#[derive(Serialize, Deserialize)]
struct StoredSession {
    homeserver: String,
    auth: StoredAuth,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredAuth {
    Matrix(MatrixSession),
    OAuth(OAuthSession),
}

fn store_dir() -> Result<PathBuf> {
    Ok(dirs::data_dir()
        .context("no data directory on this platform")?
        .join(flavor::DATA_DIR)
        .join("store"))
}

fn secret(name: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(flavor::APP_ID, name).context("the system keychain is unavailable")
}

fn read_secret(name: &str) -> Result<Option<String>> {
    match secret(name)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error).context("could not read from the system keychain"),
    }
}

fn delete_secret(name: &str) -> Result<()> {
    match secret(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error).context("could not remove from the system keychain"),
    }
}

fn write_secret(name: &str, value: &str) -> Result<()> {
    // macOS refuses to update an item written by an earlier build of the app, but lets it go.
    delete_secret(name)?;
    secret(name)?
        .set_password(value)
        .context("could not write to the system keychain")
}

fn store_key() -> Result<String> {
    if let Some(key) = read_secret(STORE_KEY)? {
        return Ok(key);
    }
    let key: String = rand::random::<[u8; 32]>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write_secret(STORE_KEY, &key)?;
    Ok(key)
}

fn is_local(homeserver: &Url) -> bool {
    homeserver.host_str().is_some_and(|host| {
        host == "localhost"
            || host.ends_with(".localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

async fn build_client(homeserver: &str) -> Result<Client> {
    let client = Client::builder()
        .server_name_or_homeserver_url(homeserver)
        .sqlite_store(store_dir()?, Some(&store_key()?))
        .with_encryption_settings(EncryptionSettings {
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
            ..Default::default()
        })
        .handle_refresh_tokens()
        .with_threading_support(ThreadingSupport::Enabled {
            with_subscriptions: false,
        })
        .build()
        .await?;
    // The dev build is the one automation drives, so it must never hold a real account.
    ensure!(
        flavor::PROD || is_local(&client.homeserver()),
        "the dev build only signs in to a homeserver on this machine"
    );
    Ok(client)
}

/// A client for a new login. The store holds one device's keys, so whatever an earlier
/// login left behind is removed first.
pub async fn new_client(homeserver: &str) -> Result<Client> {
    clear()?;
    build_client(homeserver).await
}

pub async fn restore() -> Result<Option<Client>> {
    let Some(stored) = read_secret(SESSION)? else {
        return Ok(None);
    };
    let stored: StoredSession =
        serde_json::from_str(&stored).context("the saved session is unreadable")?;
    let client = build_client(&stored.homeserver).await?;
    match stored.auth {
        StoredAuth::Matrix(session) => client.restore_session(session).await?,
        StoredAuth::OAuth(session) => client.restore_session(session).await?,
    }
    Ok(Some(client))
}

pub fn save(client: &Client) -> Result<()> {
    let auth = match client.session().context("the client is not logged in")? {
        AuthSession::Matrix(session) => StoredAuth::Matrix(session),
        AuthSession::OAuth(session) => StoredAuth::OAuth(*session),
        _ => bail!("unsupported session type"),
    };
    let stored = StoredSession {
        homeserver: client.homeserver().to_string(),
        auth,
    };
    write_secret(SESSION, &serde_json::to_string(&stored)?)
}

pub fn clear() -> Result<()> {
    let store = store_dir()?;
    if store.exists() {
        std::fs::remove_dir_all(&store)?;
    }
    delete_secret(SESSION)?;
    delete_secret(STORE_KEY)
}
