use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::authentication::oauth::OAuthSession;
use matrix_sdk::{AuthSession, Client};
use serde::{Deserialize, Serialize};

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

fn data_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("MURMURE_DATA_DIR") {
        return Ok(PathBuf::from(dir));
    }
    Ok(dirs::data_dir()
        .context("no data directory on this platform")?
        .join("murmure"))
}

fn session_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("session.json"))
}

async fn build_client(homeserver: &str) -> Result<Client> {
    let client = Client::builder()
        .server_name_or_homeserver_url(homeserver)
        .sqlite_store(data_dir()?.join("store"), None)
        .handle_refresh_tokens()
        .build()
        .await?;
    Ok(client)
}

/// A client for a new login. The store holds one device's keys, so whatever an earlier
/// login left behind is removed first.
pub async fn new_client(homeserver: &str) -> Result<Client> {
    clear()?;
    build_client(homeserver).await
}

pub async fn restore() -> Result<Option<Client>> {
    let path = session_file()?;
    if !path.exists() {
        return Ok(None);
    }
    let stored: StoredSession = serde_json::from_slice(&std::fs::read(&path)?)
        .context("the saved session is unreadable")?;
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
    let path = session_file()?;
    std::fs::create_dir_all(data_dir()?)?;
    write_private(&path, &serde_json::to_vec_pretty(&stored)?)?;
    Ok(())
}

pub fn clear() -> Result<()> {
    let dir = data_dir()?;
    for path in [dir.join("session.json"), dir.join("store")] {
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else if path.exists() {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes)?;
    Ok(())
}
