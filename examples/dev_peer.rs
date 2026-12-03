//! A trusted second session of a test account, driven by scripts/dev-peer.sh.
#![recursion_limit = "256"]

use std::path::PathBuf;
use std::pin::pin;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures_util::StreamExt as _;
use matrix_sdk::Client;
use matrix_sdk::config::SyncSettings;
use matrix_sdk::encryption::verification::{
    SasState, VerificationRequest, VerificationRequestState,
};
use matrix_sdk::ruma::api::client::uiaa;
use matrix_sdk::ruma::events::key::verification::request::ToDeviceKeyVerificationRequestEvent;

const HOMESERVER: &str = "http://localhost:8008";

#[tokio::main]
async fn main() -> Result<()> {
    let user = std::env::var("MURMURE_DEV_LOGIN").context("MURMURE_DEV_LOGIN is not set")?;
    let password =
        std::env::var("MURMURE_DEV_PASSWORD").context("MURMURE_DEV_PASSWORD is not set")?;
    let key_file = PathBuf::from(std::env::args().nth(1).context("pass the key file path")?);
    let trigger = key_file.with_extension("request");

    let client = Client::builder().homeserver_url(HOMESERVER).build().await?;
    client
        .matrix_auth()
        .login_username(&user, &password)
        .initial_device_display_name("Murmure dev peer")
        .await?;
    tokio::spawn({
        let client = client.clone();
        async move { client.sync(SyncSettings::default()).await }
    });

    let encryption = client.encryption();
    encryption.wait_for_e2ee_initialization_tasks().await;
    if let Err(error) = encryption.bootstrap_cross_signing(None).await {
        let response = error.as_uiaa_response().context("cross-signing failed")?;
        let mut auth = uiaa::Password::new(
            uiaa::UserIdentifier::Matrix(uiaa::MatrixUserIdentifier::new(user.clone())),
            password,
        );
        auth.session = response.session.clone();
        encryption
            .bootstrap_cross_signing(Some(uiaa::AuthData::Password(auth)))
            .await?;
    }
    let recovery = encryption.recovery();
    let _ = recovery.disable().await;
    let _ = encryption.backups().disable_and_delete().await;
    std::fs::write(&key_file, recovery.enable().await?)?;
    println!("ready");

    client.add_event_handler(
        |event: ToDeviceKeyVerificationRequestEvent, client: Client| async move {
            let request = client
                .encryption()
                .get_verification_request(&event.sender, &event.content.transaction_id)
                .await;
            if let Some(request) = request {
                println!("request received");
                // Awaiting here would hold up the sync loop the verification depends on.
                tokio::spawn(async move { report(drive(request, false).await) });
            }
        },
    );

    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if std::fs::remove_file(&trigger).is_ok() {
            let user_id = client.user_id().context("no user")?;
            let identity = encryption
                .get_user_identity(user_id)
                .await?
                .context("no identity")?;
            println!("request sent");
            let request = identity.request_verification().await?;
            tokio::spawn(async move { report(drive(request, true).await) });
        }
    }
}

fn report(outcome: Result<()>) {
    match outcome {
        Ok(()) => println!("verified"),
        Err(error) => println!("failed: {error:#}"),
    }
}

async fn drive(request: VerificationRequest, ours: bool) -> Result<()> {
    let mut changes = pin!(request.changes());
    if !ours {
        request.accept().await?;
    }
    let mut state = request.state();
    let sas = loop {
        match state {
            VerificationRequestState::Ready { .. } if ours => {
                if let Some(sas) = request.start_sas().await? {
                    break sas;
                }
            }
            VerificationRequestState::Transitioned { verification } => {
                break verification.sas().context("not an emoji verification")?;
            }
            VerificationRequestState::Done => return Ok(()),
            VerificationRequestState::Cancelled(info) => bail!("{}", info.reason()),
            _ => {}
        }
        state = changes.next().await.context("the request ended")?;
    };

    let mut changes = pin!(sas.changes());
    let mut state = sas.state();
    loop {
        match state {
            SasState::Started { .. } => sas.accept().await?,
            SasState::KeysExchanged { emojis, .. } => {
                let names: Vec<_> = emojis
                    .iter()
                    .flat_map(|emojis| emojis.emojis.iter().map(|emoji| emoji.description))
                    .collect();
                println!("emoji: {}", names.join(", "));
                sas.confirm().await?;
            }
            SasState::Done { .. } => return Ok(()),
            SasState::Cancelled(info) => bail!("{}", info.reason()),
            _ => {}
        }
        state = changes.next().await.context("the verification ended")?;
    }
}
