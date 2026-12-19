//! Interchangeable source tasks feeding the shared watch store.
mod fields;
#[allow(dead_code)]
mod api {
    tonic::include_proto!("sc.game.telemetry.v1");
}

use anyhow::{Context, Result, ensure};
use api::{
    ContractDetails, TelemetryStreamRequest,
    game_telemetry_service_client::GameTelemetryServiceClient,
};
use scta_core::{Monitor, Property, Publisher, Snapshot, State, Value};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{self, MissedTickBehavior};
use tonic::{
    Code, Request,
    metadata::{Ascii, MetadataValue},
    transport::Endpoint,
};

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

fn bearer(secret: &str) -> Result<MetadataValue<Ascii>> {
    ensure!(
        (1..=128).contains(&secret.len()) && secret.bytes().all(|b| (32..=126).contains(&b)),
        "Enter the game telemetry passphrase (1–128 printable ASCII characters)"
    );
    let mut value: MetadataValue<Ascii> = format!("Bearer {secret}")
        .parse()
        .context("Invalid passphrase format")?;
    value.set_sensitive(true);
    Ok(value)
}

/// Runs until cancellation, consumer shutdown, or an error requiring user input.
pub async fn live(address: SocketAddr, secret: String, tx: Publisher, log: Monitor) {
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
    let mut delay = Duration::from_secs(1);
    loop {
        update(State::Connecting);
        log.push(format!("Connecting to {address}"));
        let mut received = false;
        let result = tokio::select! {
            _ = tx.closed() => return,
            result = receive(address, token.clone(), &tx, &log, &mut received) => result,
        };
        let error = result
            .err()
            .unwrap_or_else(|| anyhow::anyhow!("Telemetry stream ended"));
        let message = format!("{error:#}");
        update(State::Disconnected(message.clone()));
        log.push(&message);
        if error.downcast_ref::<tonic::Status>().is_some_and(|s| {
            matches!(
                s.code(),
                Code::Unauthenticated | Code::PermissionDenied | Code::Unimplemented
            )
        }) {
            return;
        }
        if received {
            delay = Duration::from_secs(1);
        }
        tokio::select! {_=tx.closed()=>return,_=time::sleep(delay)=>{}}
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

async fn receive(
    address: SocketAddr,
    token: MetadataValue<Ascii>,
    tx: &Publisher,
    log: &Monitor,
    received: &mut bool,
) -> Result<()> {
    let desc = fields::descriptor()?;
    let endpoint =
        Endpoint::from_shared(format!("http://{address}"))?.connect_timeout(Duration::from_secs(4));
    let mut client = GameTelemetryServiceClient::new(endpoint.connect().await?);
    let mut request = Request::new(TelemetryStreamRequest {});
    request.metadata_mut().insert("authorization", token);
    let mut stream = time::timeout(Duration::from_secs(5), client.telemetry_stream(request))
        .await
        .context("Telemetry handshake timed out")??
        .into_inner();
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
        sequence = Some(next);
        if !*received {
            log.push("Live telemetry connected");
            *received = true;
        }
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
        if let Some(events) = &frame.events {
            for event in &events.events {
                log.push(format!("Game event: {}", event.r#type().as_str_name()));
            }
        }
        tx.send_replace(rate.frame(fields::discover(&frame, &desc)?));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
