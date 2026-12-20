use super::*;
use api::{
    game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer},
    *,
};
use scta_core::{Receiver, store};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{net::TcpListener, sync::mpsc};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tonic::{Response, Status, transport::Server};

#[test]
fn descriptor_preserves_presence_default_values_repetition_and_enums() {
    let frame = TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: u64::MAX,
            game_time_unix_ms: 0,
        }),
        turret: Some(TurretFrame {
            light_amplification: false,
        }),
        events: Some(EventsFrame {
            events: vec![GameEvent { r#type: 1 }],
        }),
        ..Default::default()
    };
    let fields = fields::discover(&frame, &fields::descriptor().unwrap()).unwrap();
    assert_eq!(fields["header.sequence"].value, Value::Unsigned(u64::MAX));
    assert_eq!(fields["header.game_time_unix_ms"].value, Value::Signed(0));
    assert_eq!(
        fields["turret.light_amplification"].value,
        Value::Bool(false)
    );
    assert_eq!(
        fields["events.events[0].type"].value,
        Value::Enum("GAME_EVENT_TYPE_ACTOR_SPAWN".into())
    );
    assert!(!fields.keys().any(|k| k.starts_with("vehicle.")));
}

#[derive(Default)]
struct Fixture(AtomicUsize);
#[tonic::async_trait]
impl GameTelemetryService for Fixture {
    type TelemetryStreamStream = ReceiverStream<Result<TelemetryStreamResponse, Status>>;
    async fn telemetry_stream(
        &self,
        request: Request<TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        if request
            .metadata()
            .get("authorization")
            .and_then(|m| m.to_str().ok())
            != Some("Bearer fixture")
        {
            return Err(Status::unauthenticated("Incorrect test passphrase"));
        }
        let n = self.0.fetch_add(1, Ordering::SeqCst) as u64 + 1;
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(async move {
            let frame = TelemetryStreamResponse {
                header: Some(FrameHeader {
                    sequence: n,
                    game_time_unix_ms: 0,
                }),
                ..Default::default()
            };
            if tx.send(Ok(frame)).await.is_ok() {
                time::sleep(Duration::from_millis(100)).await;
            }
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }
    async fn list_triggerable_actions(
        &self,
        _: Request<ListTriggerableActionsRequest>,
    ) -> Result<Response<ListTriggerableActionsResponse>, Status> {
        Err(Status::unimplemented("fixture"))
    }
    async fn trigger_game_action(
        &self,
        _: Request<TriggerGameActionRequest>,
    ) -> Result<Response<TriggerGameActionResponse>, Status> {
        Err(Status::unimplemented("fixture"))
    }
}

async fn wait_for(rx: &mut Receiver, predicate: impl Fn(&Snapshot) -> bool) {
    time::timeout(Duration::from_secs(6), async {
        loop {
            if predicate(&rx.borrow_and_update()) {
                break;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn authenticated_stream_disconnect_reconnect_and_bad_passphrase() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(
        Server::builder()
            .add_service(GameTelemetryServiceServer::new(Fixture::default()))
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    let (tx, mut rx) = store();
    let log = Monitor::default();
    let client = tokio::spawn(live(address, "fixture".into(), tx, log.clone()));
    wait_for(&mut rx, |s| s.fresh()).await;
    wait_for(&mut rx, |s| {
        matches!(s.state, State::Disconnected(_)) && s.fields.is_empty()
    })
    .await;
    wait_for(&mut rx, |s| {
        s.fields
            .get("header.sequence")
            .is_some_and(|p| p.value == Value::Unsigned(2))
    })
    .await;
    drop(rx);
    time::timeout(Duration::from_secs(1), client)
        .await
        .unwrap()
        .unwrap();
    let (tx, rx) = store();
    time::timeout(
        Duration::from_secs(2),
        live(address, "invalid-test-secret".into(), tx, log.clone()),
    )
    .await
    .unwrap();
    assert!(matches!(&rx.borrow().state, State::Disconnected(_)));
    assert!(!log.recent().join(" ").contains("invalid-test-secret"));
    server.abort();
}
