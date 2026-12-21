use super::*;
use api::{
    game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer},
    *,
};
use scta_core::{Receiver, store};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tokio::{
    net::TcpListener,
    sync::{Notify, mpsc},
};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tonic::{Request, Response, Status, transport::Server};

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

#[derive(Clone, Default)]
struct Fixture {
    sessions: Arc<AtomicUsize>,
    lists: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<TriggerGameActionRequest>>>,
    close_stream: Option<Arc<Notify>>,
}

fn auth_error<T>(request: &Request<T>) -> Option<Status> {
    let token = request
        .metadata()
        .get("authorization")
        .and_then(|m| m.to_str().ok());
    (token != Some("Bearer fixture")).then(|| Status::unauthenticated("Incorrect test passphrase"))
}

#[tonic::async_trait]
impl GameTelemetryService for Fixture {
    type TelemetryStreamStream = ReceiverStream<Result<TelemetryStreamResponse, Status>>;
    async fn telemetry_stream(
        &self,
        request: Request<TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        if let Some(error) = auth_error(&request) {
            return Err(error);
        }
        let n = self.sessions.fetch_add(1, Ordering::SeqCst) as u64 + 1;
        let close_stream = self.close_stream.clone();
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(async move {
            let frame = TelemetryStreamResponse {
                header: Some(FrameHeader {
                    sequence: n,
                    game_time_unix_ms: 0,
                }),
                events: Some(EventsFrame {
                    events: vec![GameEvent {
                        r#type: GameEventType::ActorEnterSeat as i32,
                    }],
                }),
                ..Default::default()
            };
            if tx.send(Ok(frame.clone())).await.is_ok() && tx.send(Ok(frame)).await.is_ok() {
                if let Some(close_stream) = close_stream {
                    close_stream.notified().await;
                } else {
                    time::sleep(Duration::from_millis(100)).await;
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }
    async fn list_triggerable_actions(
        &self,
        request: Request<ListTriggerableActionsRequest>,
    ) -> Result<Response<ListTriggerableActionsResponse>, Status> {
        if let Some(error) = auth_error(&request) {
            return Err(error);
        }
        if self.close_stream.is_none() {
            return Err(Status::unimplemented("fixture"));
        }
        let action = |name: &str, holdable| TriggerableAction {
            action_name: name.into(),
            category: "Vehicle".into(),
            holdable,
        };
        let actions = if self.lists.fetch_add(1, Ordering::SeqCst) == 0 {
            vec![action("v_invoke_ping", true), action("v_gear", false)]
        } else {
            vec![action("v_lights", false)]
        };
        Ok(Response::new(ListTriggerableActionsResponse { actions }))
    }
    async fn trigger_game_action(
        &self,
        request: Request<TriggerGameActionRequest>,
    ) -> Result<Response<TriggerGameActionResponse>, Status> {
        if let Some(error) = auth_error(&request) {
            return Err(error);
        }
        let command = request.into_inner();
        let status = if command.action_name == "v_gear" {
            TriggerGameActionStatus::MapInactive
        } else {
            TriggerGameActionStatus::Ok
        };
        self.requests.lock().unwrap().push(command);
        Ok(Response::new(TriggerGameActionResponse {
            status: status as i32,
            message: String::new(),
        }))
    }
}

async fn wait_for(rx: &mut Receiver, predicate: impl Fn(&Snapshot) -> bool) {
    time::timeout(Duration::from_secs(8), async {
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
    let registry = Registry::open(None, API_PACKAGE).unwrap();
    let (client, actions) =
        start_live(address, "fixture".into(), tx, log.clone(), registry.clone());
    let mut events = actions.subscribe_events().unwrap();
    let mut second_device = actions.subscribe_events().unwrap();
    wait_for(&mut rx, |s| s.fresh()).await;
    assert_eq!(events.try_recv().unwrap(), GameEventType::ActorEnterSeat);
    assert_eq!(
        second_device.try_recv().unwrap(),
        GameEventType::ActorEnterSeat
    );
    wait_for(&mut rx, |s| {
        matches!(s.state, State::Disconnected(_)) && s.fields.is_empty()
    })
    .await;
    assert!(matches!(
        events.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(registry.paths()["header.sequence"], "uint64");
    let disconnected_at = time::Instant::now();
    wait_for(&mut rx, |s| {
        s.fields
            .get("header.sequence")
            .is_some_and(|p| p.value == Value::Unsigned(2))
    })
    .await;
    assert!(disconnected_at.elapsed() >= Duration::from_secs(4));
    drop(rx);
    time::timeout(Duration::from_secs(1), client)
        .await
        .unwrap()
        .unwrap();
    let (tx, rx) = store();
    let (client, _) = start_live(
        address,
        "invalid-test-secret".into(),
        tx,
        log.clone(),
        Registry::open(None, API_PACKAGE).unwrap(),
    );
    time::timeout(Duration::from_secs(2), client)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&rx.borrow().state, State::Disconnected(message) if message.contains("Check the passphrase"))
    );
    assert!(!log.recent().join(" ").contains("invalid-test-secret"));
    server.abort();
}

#[tokio::test]
async fn discovers_and_triggers_actions_only_for_the_current_live_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let disconnect = Arc::new(Notify::new());
    let fixture = Fixture {
        close_stream: Some(disconnect.clone()),
        ..Default::default()
    };
    let server = tokio::spawn(
        Server::builder()
            .add_service(GameTelemetryServiceServer::new(fixture.clone()))
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    let (tx, mut rx) = store();
    let (client, actions) = start_live(
        address,
        "fixture".into(),
        tx,
        Monitor::default(),
        Registry::open(None, API_PACKAGE).unwrap(),
    );
    let wait_for_catalog = || async {
        time::timeout(Duration::from_secs(8), async {
            loop {
                if let Ok(catalog) = actions.catalog() {
                    break catalog;
                }
                time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    };
    let catalog = wait_for_catalog().await;
    assert_eq!(catalog[0].action_name, "v_gear");
    assert_eq!(catalog[1].action_name, "v_invoke_ping");
    assert!(catalog[1].holdable);

    assert!(actions.trigger("unknown", None).await.is_err());
    assert!(actions.trigger("v_gear", Some(500)).await.is_err());
    assert!(fixture.requests.lock().unwrap().is_empty());
    actions.trigger("v_invoke_ping", None).await.unwrap();
    actions.trigger("v_invoke_ping", Some(500)).await.unwrap();
    let error = actions.trigger("v_gear", None).await.unwrap_err();
    assert!(error.to_string().contains("MapInactive"));
    {
        let requests = fixture.requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].action_name, "v_invoke_ping");
        assert_eq!(requests[0].hold_ms, None);
        assert_eq!(requests[1].hold_ms, Some(500));
    }
    assert_eq!(fixture.lists.load(Ordering::SeqCst), 1);

    let old_command = actions.trigger("v_invoke_ping", None);
    disconnect.notify_one();
    wait_for(&mut rx, |frame| {
        matches!(frame.state, State::Disconnected(_))
    })
    .await;
    assert!(actions.catalog().is_err());
    assert!(actions.trigger("v_invoke_ping", None).await.is_err());
    let catalog = wait_for_catalog().await;
    assert_eq!(catalog[0].action_name, "v_lights");
    assert!(
        old_command
            .await
            .unwrap_err()
            .to_string()
            .contains("connection changed")
    );
    assert!(actions.trigger("v_invoke_ping", None).await.is_err());
    actions.trigger("v_lights", None).await.unwrap();
    assert_eq!(fixture.lists.load(Ordering::SeqCst), 2);
    assert_eq!(fixture.requests.lock().unwrap().len(), 4);

    client.abort();
    assert!(client.await.unwrap_err().is_cancelled());
    assert!(actions.catalog().is_err());
    server.abort();
}
