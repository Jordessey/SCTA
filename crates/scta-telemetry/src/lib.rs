//! Interchangeable source tasks feeding the shared watch store.
mod actions;
mod fields;
#[allow(dead_code)]
mod api {
    tonic::include_proto!("sc.game.telemetry.v1");
}

use actions::{ActionPublisher, authorized};
use anyhow::{Context, Result, ensure};
use api::{
    ContractDetails, TelemetryStreamRequest, TelemetryStreamResponse,
    game_telemetry_service_client::GameTelemetryServiceClient,
};
use scta_core::{Monitor, Property, Publisher, Snapshot, State, Value, registry::Registry};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::broadcast,
    task::JoinHandle,
    time::{self, MissedTickBehavior},
};
use tonic::{
    Code, Streaming,
    metadata::{Ascii, MetadataValue},
    transport::Endpoint,
};

pub use actions::{GameActions, MAX_HOLD_MS, TriggerableAction};
pub use api::game_event::GameEventType;

pub const API_PACKAGE: &str = "sc.game.telemetry.v1";

/// Stable cache key for the bundled protocol descriptor. This is a change
/// detector, not a security digest. The SDK does not advertise a server version.
pub fn schema_key() -> String {
    let hash = fields::SCHEMA
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    format!("{API_PACKAGE}/{hash:016x}")
}

pub fn game_event_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let pool = prost_reflect::DescriptorPool::decode(fields::SCHEMA)
            .expect("bundled telemetry descriptor");
        let descriptor = pool
            .get_enum_by_name("sc.game.telemetry.v1.GameEvent.GameEventType")
            .expect("bundled game event enum");
        descriptor
            .values()
            .filter(|value| value.number() != 0)
            .map(|value| value.name().to_owned())
            .collect()
    })
}

struct LiveData {
    events: broadcast::Sender<GameEventType>,
    registry: Registry,
}

#[derive(Default)]
struct Rate {
    last: Option<Instant>,
    average: Option<f64>,
}
impl Rate {
    fn frame(&mut self, fields: BTreeMap<String, Property>) -> Arc<Snapshot> {
        let now = Instant::now();
        if let Some(previous) = self.last {
            let delta = now.duration_since(previous).as_secs_f64();
            if delta > 0.0 {
                self.average = Some(self.average.map_or(delta, |old| old * 0.9 + delta * 0.1));
            }
        }
        self.last = Some(now);
        Arc::new(Snapshot {
            state: State::Streaming,
            received: Some(now),
            hz: self.average.map(|dt| 1.0 / dt),
            fields,
        })
    }
}

pub async fn simulate(tx: Publisher) {
    let mut ticks = time::interval(Duration::from_millis(100));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let started = Instant::now();
    let mut rate = Rate::default();
    loop {
        tokio::select! {biased; _=tx.closed()=>break,_=ticks.tick()=>{}}
        let phase = started.elapsed().as_secs_f64() * 0.4;
        let fields = [
            (
                "sim.speed",
                Property {
                    kind: "double",
                    value: Value::Float(140.0 + 100.0 * phase.sin()),
                },
            ),
            (
                "sim.altitude",
                Property {
                    kind: "double",
                    value: Value::Float(500.0 + 400.0 * phase.cos()),
                },
            ),
            (
                "sim.gear",
                Property {
                    kind: "bool",
                    value: Value::Bool(phase.sin() < 0.0),
                },
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        tx.send_replace(rate.frame(fields));
    }
}

pub fn validate_passphrase(secret: &str) -> Result<()> {
    ensure!(
        (1..=128).contains(&secret.len()) && secret.bytes().all(|b| (32..=126).contains(&b)),
        "Enter the game telemetry passphrase (1–128 printable ASCII characters)"
    );
    Ok(())
}

fn bearer(secret: &str) -> Result<MetadataValue<Ascii>> {
    validate_passphrase(secret)?;
    let mut value: MetadataValue<Ascii> = format!("Bearer {secret}")
        .parse()
        .context("Invalid passphrase format")?;
    value.set_sensitive(true);
    Ok(value)
}

/// Starts the live source and returns its task and current game action catalog.
pub fn start_live(
    address: SocketAddr,
    secret: String,
    tx: Publisher,
    log: Monitor,
    registry: Registry,
) -> (JoinHandle<()>, GameActions) {
    let (events, _) = broadcast::channel(128);
    let (publisher, actions) = ActionPublisher::store(events.downgrade());
    let task = tokio::spawn(live(
        address,
        secret,
        tx,
        log,
        publisher,
        LiveData { events, registry },
    ));
    (task, actions)
}

async fn live(
    address: SocketAddr,
    secret: String,
    tx: Publisher,
    log: Monitor,
    actions: ActionPublisher,
    data: LiveData,
) {
    const RETRY_DELAY: Duration = Duration::from_secs(5);
    let update = |state: State| {
        tx.send_replace(Arc::new(Snapshot::status(state)));
    };
    let token = match bearer(&secret) {
        Ok(v) => v,
        Err(e) => {
            log.push(e.to_string());
            update(State::Disconnected(e.to_string()));
            return;
        }
    };
    drop(secret);
    loop {
        update(State::Connecting);
        log.push(format!("Connecting to {address}"));
        let result = tokio::select! {
            _ = tx.closed() => return,
            result = receive(address, token.clone(), &tx, &log, &actions, &data) => result,
        };
        actions.offline();
        let error = result
            .err()
            .unwrap_or_else(|| anyhow::anyhow!("Telemetry stream ended"));
        update(State::Disconnected(connection_message(&error).into()));
        log.push(format!("Telemetry connection at {address}: {error:#}"));
        if error.downcast_ref::<tonic::Status>().is_some_and(|s| {
            matches!(
                s.code(),
                Code::Unauthenticated | Code::PermissionDenied | Code::Unimplemented
            )
        }) {
            return;
        }
        tokio::select! {
            _ = tx.closed() => return,
            _ = time::sleep(RETRY_DELAY) => {}
        }
    }
}

fn connection_message(error: &anyhow::Error) -> &'static str {
    match error
        .downcast_ref::<tonic::Status>()
        .map(tonic::Status::code)
    {
        Some(Code::Unauthenticated | Code::PermissionDenied) => {
            "The game rejected the telemetry connection. Check the passphrase and apply the source again."
        }
        Some(Code::Unimplemented) => "This game build does not offer a compatible telemetry API.",
        _ => {
            "Game telemetry is unavailable. Check that Star Citizen is running, Game Telemetry is enabled, and the address is correct. SCTA will retry automatically."
        }
    }
}

async fn receive(
    address: SocketAddr,
    token: MetadataValue<Ascii>,
    tx: &Publisher,
    log: &Monitor,
    actions: &ActionPublisher,
    data: &LiveData,
) -> Result<()> {
    let endpoint =
        Endpoint::from_shared(format!("http://{address}"))?.connect_timeout(Duration::from_secs(4));
    let mut client = GameTelemetryServiceClient::new(endpoint.connect().await?);
    let request = authorized(TelemetryStreamRequest {}, &token);
    let stream = time::timeout(Duration::from_secs(5), client.telemetry_stream(request))
        .await
        .context("Telemetry handshake timed out")??
        .into_inner();
    let frames = receive_frames(stream, tx, log, data);
    tokio::pin!(frames);
    tokio::select! {
        result = &mut frames => result,
        () = actions.discover(client, token, log) => frames.await,
    }
}

async fn receive_frames(
    mut stream: Streaming<TelemetryStreamResponse>,
    tx: &Publisher,
    log: &Monitor,
    data: &LiveData,
) -> Result<()> {
    let desc = fields::descriptor()?;
    let mut sequence = None;
    let mut rate = Rate::default();
    let mut cached: Option<(u32, Option<ContractDetails>)> = None;
    while let Some(mut frame) = time::timeout(Duration::from_secs(10), stream.message())
        .await
        .context("Telemetry stream timed out")??
    {
        let next = frame
            .header
            .as_ref()
            .context("Telemetry frame has no header")?
            .sequence;
        if sequence == Some(next) {
            continue;
        }
        if sequence.is_none() {
            log.push("Live telemetry connected");
        }
        sequence = Some(next);
        if let Some(contract) = frame
            .actor
            .as_mut()
            .and_then(|a| a.state.as_mut())
            .and_then(|s| s.tracked_contract.as_mut())
        {
            if contract.details.is_none()
                && let Some((r, details)) = &cached
                && *r == contract.revision
            {
                contract.details = details.clone();
            }
            cached = Some((contract.revision, contract.details.clone()));
        } else {
            cached = None;
        }
        let properties = fields::discover(&frame, &desc)?;
        let changed = data.registry.observe(&properties);
        tx.send_replace(rate.frame(properties));
        if let Some(events) = &frame.events {
            for event in &events.events {
                if let Ok(kind) = GameEventType::try_from(event.r#type) {
                    log.push(format!("Game event: {}", kind.as_str_name()));
                    if kind != GameEventType::Unspecified {
                        let _ = data.events.send(kind);
                    }
                } else {
                    log.push(format!("Unknown game event: {}", event.r#type));
                }
            }
        }
        if changed {
            let registry = data.registry.clone();
            match tokio::task::spawn_blocking(move || registry.save()).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => log.push(format!(
                    "Could not save telemetry field registry: {error:#}"
                )),
                Err(error) => log.push(format!("Telemetry registry task failed: {error}")),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
