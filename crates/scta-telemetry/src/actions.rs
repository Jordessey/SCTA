//! Action catalog and authenticated commands for the current live game session.
use crate::api::{
    ListTriggerableActionsRequest, TriggerGameActionRequest, TriggerGameActionStatus,
    game_telemetry_service_client::GameTelemetryServiceClient,
};
use anyhow::{Context, Result, bail, ensure};
use scta_core::Monitor;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{broadcast, watch},
    time,
};
use tonic::{
    Request,
    metadata::{Ascii, MetadataValue},
    transport::Channel,
};

pub use crate::api::TriggerableAction;

pub const MAX_HOLD_MS: u32 = 10_000;
const RPC_TIMEOUT: Duration = Duration::from_secs(3);
const OFFLINE: &str = "Live game actions are unavailable";

#[derive(Clone)]
pub struct GameActions {
    catalog: watch::Receiver<Catalog>,
    events: broadcast::WeakSender<crate::GameEventType>,
}

#[derive(Clone)]
enum Catalog {
    Unavailable(Arc<str>),
    Ready(Arc<Session>),
}

struct Session {
    actions: Arc<[TriggerableAction]>,
    client: GameTelemetryServiceClient<Channel>,
    token: MetadataValue<Ascii>,
}

impl GameActions {
    pub fn subscribe_events(&self) -> Option<broadcast::Receiver<crate::GameEventType>> {
        Some(self.events.upgrade()?.subscribe())
    }

    /// The supported action IDs, categories and hold capabilities from the live SDK.
    pub fn catalog(&self) -> Result<Arc<[TriggerableAction]>, Arc<str>> {
        if self.catalog.has_changed().is_err() {
            return Err(OFFLINE.into());
        }
        match &*self.catalog.borrow() {
            Catalog::Unavailable(reason) => Err(Arc::clone(reason)),
            Catalog::Ready(session) => Ok(Arc::clone(&session.actions)),
        }
    }

    /// Captures the current connection when the command is accepted.
    pub fn trigger(
        &self,
        name: &str,
        hold_ms: Option<u32>,
    ) -> impl Future<Output = Result<()>> + use<> {
        let mut state = self.catalog.clone();
        let current = state.borrow_and_update().clone();
        let name = name.to_owned();
        async move {
            ensure!(state.has_changed().is_ok(), "{OFFLINE}");
            let session = match current {
                Catalog::Unavailable(reason) => bail!("{reason}"),
                Catalog::Ready(session) => session,
            };
            let index = session
                .actions
                .binary_search_by(|action| action.action_name.as_str().cmp(&name))
                .ok()
                .with_context(|| format!("Unknown game action {name}"))?;
            if let Some(ms) = hold_ms.filter(|ms| *ms > 0) {
                ensure!(ms <= MAX_HOLD_MS, "Hold exceeds {MAX_HOLD_MS} ms");
                ensure!(
                    session.actions[index].holdable,
                    "Action does not support holding"
                );
            }
            let mut client = session.client.clone();
            let request = authorized(
                TriggerGameActionRequest {
                    action_name: name,
                    hold_ms,
                },
                &session.token,
            );
            let response = tokio::select! {
                biased;
                _ = state.changed() => bail!("Live game connection changed"),
                result = time::timeout(RPC_TIMEOUT, client.trigger_game_action(request)) => {
                    result.context("Game action timed out")??.into_inner()
                }
            };
            ensure!(
                response.status == TriggerGameActionStatus::Ok as i32,
                "Game returned {:?}: {}",
                TriggerGameActionStatus::try_from(response.status)
                    .unwrap_or(TriggerGameActionStatus::Unspecified),
                response.message
            );
            Ok(())
        }
    }
}

pub(super) struct ActionPublisher(watch::Sender<Catalog>);

impl ActionPublisher {
    pub fn store(events: broadcast::WeakSender<crate::GameEventType>) -> (Self, GameActions) {
        let (tx, rx) = watch::channel(Catalog::Unavailable(OFFLINE.into()));
        (
            Self(tx),
            GameActions {
                catalog: rx,
                events,
            },
        )
    }

    pub fn offline(&self) {
        self.0.send_replace(Catalog::Unavailable(OFFLINE.into()));
    }

    pub async fn discover(
        &self,
        mut client: GameTelemetryServiceClient<Channel>,
        token: MetadataValue<Ascii>,
        log: &Monitor,
    ) {
        self.0
            .send_replace(Catalog::Unavailable("Loading game actions…".into()));
        let list = time::timeout(
            RPC_TIMEOUT,
            client.list_triggerable_actions(authorized(ListTriggerableActionsRequest {}, &token)),
        )
        .await
        .context("Game action list timed out")
        .and_then(|result| result.context("Could not load game actions"));
        let state = match list {
            Ok(response) => {
                let mut actions = response.into_inner().actions;
                actions.sort_unstable_by(|a, b| a.action_name.cmp(&b.action_name));
                Catalog::Ready(Arc::new(Session {
                    actions: actions.into(),
                    client,
                    token,
                }))
            }
            Err(error) => {
                let reason = format!("{error:#}");
                log.push(&reason);
                Catalog::Unavailable(reason.into())
            }
        };
        self.0.send_replace(state);
    }
}

pub(super) fn authorized<T>(body: T, token: &MetadataValue<Ascii>) -> Request<T> {
    let mut request = Request::new(body);
    request
        .metadata_mut()
        .insert("authorization", token.clone());
    request
}
