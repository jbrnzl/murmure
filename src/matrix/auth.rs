use std::net::{Ipv4Addr, Ipv6Addr};

use anyhow::{Context as _, Result};
use matrix_sdk::Client;
use matrix_sdk::authentication::oauth::ClientRegistrationData;
use matrix_sdk::authentication::oauth::registration::{
    ApplicationType, ClientMetadata, Localized, OAuthGrantType,
};
use matrix_sdk::reqwest::Url;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::utils::UrlOrQuery;
use matrix_sdk::utils::local_server::LocalServerBuilder;
use tokio::sync::mpsc::UnboundedSender;

use super::{Event, session};

const DEVICE_NAME: &str = "Murmure";
// Shown on the homeserver's consent screen; OAuth servers require an https URL here.
const CLIENT_URI: &str = "https://murmure.invalid/";

pub async fn login_password(homeserver: &str, username: &str, password: &str) -> Result<Client> {
    let client = session::new_client(homeserver).await?;
    client
        .matrix_auth()
        .login_username(username, password)
        .initial_device_display_name(DEVICE_NAME)
        .send()
        .await?;
    session::save(&client)?;
    Ok(client)
}

pub async fn login_browser(homeserver: &str, events: &UnboundedSender<Event>) -> Result<Client> {
    let client = session::new_client(homeserver).await?;

    if client.oauth().server_metadata().await.is_ok() {
        let (redirect_uri, redirect) = LocalServerBuilder::new().spawn().await?;
        let authorization = client
            .oauth()
            .login(redirect_uri, None, Some(registration()?), None)
            .build()
            .await?;
        let _ = events.send(Event::OpenUrl(authorization.url.to_string()));
        let query = redirect
            .await
            .context("the browser sign-in did not complete")?;
        client
            .oauth()
            .finish_login(UrlOrQuery::Query(query.0))
            .await?;
    } else {
        let events = events.clone();
        client
            .matrix_auth()
            .login_sso(move |url| {
                let _ = events.send(Event::OpenUrl(url));
                async { Ok(()) }
            })
            .initial_device_display_name(DEVICE_NAME)
            .send()
            .await?;
    }

    session::save(&client)?;
    Ok(client)
}

fn registration() -> Result<ClientRegistrationData> {
    let client_uri = Localized::new(Url::parse(CLIENT_URI)?, []);
    let metadata = ClientMetadata {
        client_name: Some(Localized::new(DEVICE_NAME.to_owned(), [])),
        ..ClientMetadata::new(
            ApplicationType::Native,
            // Loopback redirects may use any port, so the bare hosts are registered.
            vec![OAuthGrantType::AuthorizationCode {
                redirect_uris: vec![
                    Url::parse(&format!("http://{}/", Ipv4Addr::LOCALHOST))?,
                    Url::parse(&format!("http://[{}]/", Ipv6Addr::LOCALHOST))?,
                ],
            }],
            client_uri,
        )
    };
    Ok(Raw::new(&metadata)?.into())
}
