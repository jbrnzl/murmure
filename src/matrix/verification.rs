use std::pin::pin;

use anyhow::{Context as _, Result, bail};
use futures_util::StreamExt as _;
use matrix_sdk::Client;
use matrix_sdk::encryption::VerificationState;
use matrix_sdk::encryption::recovery::RecoveryState;
use matrix_sdk::encryption::verification::{
    SasState, SasVerification, VerificationRequest, VerificationRequestState,
};
use matrix_sdk::ruma::events::key::verification::request::ToDeviceKeyVerificationRequestEvent;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

use super::{Command, Event};
use crate::model::{Trust, Verifying};

pub enum Answer {
    Accept,
    Match,
    Mismatch,
    Cancel,
}

pub struct Flow {
    answers: UnboundedSender<Answer>,
    task: JoinHandle<()>,
}

impl Flow {
    pub fn answer(&self, answer: Answer) {
        let _ = self.answers.send(answer);
    }

    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

impl Drop for Flow {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn watch_trust(client: Client, events: UnboundedSender<Event>) {
    let encryption = client.encryption();
    encryption.wait_for_e2ee_initialization_tasks().await;
    if let Some(user_id) = client.user_id() {
        let _ = encryption.request_user_identity(user_id).await;
    }

    let mut verification = encryption.verification_state();
    let mut recovery = pin!(encryption.recovery().state_stream());
    loop {
        let _ = events.send(Event::Trust(trust(&client, verification.get()).await));
        tokio::select! {
            state = verification.next() => if state.is_none() { break },
            state = recovery.next() => if state.is_none() { break },
        }
    }
}

async fn trust(client: &Client, state: VerificationState) -> Trust {
    match state {
        VerificationState::Unknown => Trust::Unknown,
        VerificationState::Verified => Trust::Verified,
        VerificationState::Unverified => {
            let encryption = client.encryption();
            let identity = match client.user_id() {
                Some(user_id) => encryption.get_user_identity(user_id).await.ok().flatten(),
                None => None,
            };
            // Without an identity or a recovery key on the account, there is nothing to verify against.
            let recoverable = encryption.recovery().state() != RecoveryState::Disabled;
            if identity.is_some() || recoverable {
                Trust::Unverified
            } else {
                Trust::Unset
            }
        }
    }
}

/// Forwards requests from the account's other devices; other users' requests are left alone.
pub fn watch_requests(client: &Client, commands: UnboundedSender<Command>) {
    client.add_event_handler(
        move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
            let commands = commands.clone();
            async move {
                if client.user_id() == Some(&*event.sender) {
                    let _ = commands.send(Command::IncomingVerification(
                        event.content.transaction_id.to_string(),
                    ));
                }
            }
        },
    );
}

pub async fn recover(client: Client, key: String, events: UnboundedSender<Event>) {
    let outcome = client.encryption().recovery().recover(key.trim()).await;
    let _ = events.send(Event::Verifying(match outcome {
        Ok(()) => Verifying::Done,
        Err(_) => Verifying::Failed(
            "That recovery key did not work. Check it, and your connection, then try again.".into(),
        ),
    }));
}

pub async fn outgoing(client: &Client, events: &UnboundedSender<Event>) -> Result<Flow> {
    let user_id = client.user_id().context("the session has no user")?;
    let identity = client
        .encryption()
        .get_user_identity(user_id)
        .await?
        .context("this account has no other verified device")?;
    let request = identity.request_verification().await?;
    Ok(flow(request, false, events.clone()))
}

pub async fn incoming(
    client: &Client,
    flow_id: &str,
    events: &UnboundedSender<Event>,
) -> Result<Flow> {
    let user_id = client.user_id().context("the session has no user")?;
    anyhow::ensure!(
        client.encryption().verification_state().get() == VerificationState::Verified,
        "an unverified session cannot verify another one"
    );
    let request = client
        .encryption()
        .get_verification_request(user_id, flow_id)
        .await
        .context("the verification request is gone")?;
    Ok(flow(request, true, events.clone()))
}

fn flow(request: VerificationRequest, incoming: bool, events: UnboundedSender<Event>) -> Flow {
    let (answers, answer_rx) = unbounded_channel();
    let task = tokio::spawn(async move {
        if let Err(error) = run(&request, incoming, &events, answer_rx).await {
            let _ = request.cancel().await;
            let _ = events.send(Event::Verifying(Verifying::Failed(
                format!("{error:#}").into(),
            )));
        }
    });
    Flow { answers, task }
}

async fn run(
    request: &VerificationRequest,
    incoming: bool,
    events: &UnboundedSender<Event>,
    mut answers: UnboundedReceiver<Answer>,
) -> Result<()> {
    let show = |step| {
        let _ = events.send(Event::Verifying(step));
    };

    let mut changes = pin!(request.changes());
    if incoming {
        show(Verifying::Incoming);
        match answers.recv().await {
            Some(Answer::Accept) => request.accept().await?,
            _ => return Ok(request.cancel().await?),
        }
    }
    show(Verifying::Waiting);

    let mut state = request.state();
    let sas = loop {
        match state {
            VerificationRequestState::Ready { .. } if !incoming => {
                if let Some(sas) = request.start_sas().await? {
                    break sas;
                }
            }
            VerificationRequestState::Transitioned { verification } => {
                break verification
                    .sas()
                    .context("the other device chose a method Murmure does not support")?;
            }
            VerificationRequestState::Done => {
                show(Verifying::Done);
                return Ok(());
            }
            VerificationRequestState::Cancelled(info) => bail!("{}", info.reason()),
            _ => {}
        }
        state = tokio::select! {
            state = changes.next() => state.context("the verification ended early")?,
            _ = answers.recv() => return Ok(request.cancel().await?),
        };
    };

    compare(&sas, events, answers).await
}

async fn compare(
    sas: &SasVerification,
    events: &UnboundedSender<Event>,
    mut answers: UnboundedReceiver<Answer>,
) -> Result<()> {
    let show = |step| {
        let _ = events.send(Event::Verifying(step));
    };

    let mut changes = pin!(sas.changes());
    let mut state = sas.state();
    loop {
        match state {
            SasState::Started { .. } => sas.accept().await?,
            SasState::KeysExchanged { emojis, .. } => {
                let emojis = emojis.context("the other device cannot compare emoji")?;
                show(Verifying::Emoji(
                    emojis
                        .emojis
                        .iter()
                        .map(|emoji| (emoji.symbol.into(), emoji.description.into()))
                        .collect(),
                ));
            }
            SasState::Done { .. } => {
                show(Verifying::Done);
                return Ok(());
            }
            SasState::Cancelled(info) => bail!("{}", info.reason()),
            _ => {}
        }
        state = loop {
            tokio::select! {
                state = changes.next() => break state.context("the verification ended early")?,
                answer = answers.recv() => match answer {
                    Some(Answer::Match) => {
                        sas.confirm().await?;
                        show(Verifying::Confirming);
                    }
                    Some(Answer::Mismatch) => {
                        sas.mismatch().await?;
                        bail!("The emoji did not match, so nothing was verified.");
                    }
                    _ => return Ok(sas.cancel().await?),
                },
            }
        };
    }
}
