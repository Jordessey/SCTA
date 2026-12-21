use scta_core::{Monitor, config::Device, store};
use scta_core::{Property, Snapshot, State, Value};
use scta_serial::{Recorder, Worker};
use tokio::{
    task::yield_now,
    time::{self, Duration},
};

#[tokio::test(start_paused = true)]
async fn simulation_to_bytes_skips_missed_ticks_and_stops() {
    let (tx, mut rx) = store();
    let source = tokio::spawn(scta_telemetry::simulate(tx));
    rx.changed().await.unwrap();
    let recorder = Recorder::default();
    let device = Device {
        template: r"G={sim.gear};X={absent};Y={absent|NA}\r\n".into(),
        frequency_hz: 10,
        ..Default::default()
    };
    let w = Worker::connect(
        device.clone(),
        rx.clone(),
        Monitor::default(),
        recorder.clone(),
    )
    .unwrap();
    time::advance(Duration::from_millis(1)).await;
    yield_now().await;
    assert_eq!(recorder.messages(), [b"G=false;X=null;Y=NA\r\n"]);
    time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert_eq!(recorder.messages().len(), 2);
    w.close().await;
    time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert_eq!(recorder.messages().len(), 2);
    let mut other = device.clone();
    other.template = "{missing}".into();
    let null_recorder = Recorder::default();
    let null_worker =
        Worker::connect(other, rx.clone(), Monitor::default(), null_recorder.clone()).unwrap();
    let good = Worker::connect(device, rx.clone(), Monitor::default(), recorder.clone()).unwrap();
    for _ in 0..40 {
        time::advance(Duration::from_millis(100)).await;
        yield_now().await;
    }
    assert_eq!(recorder.messages().len(), 32);
    assert!(good.stats.borrow().messages >= 39);
    assert!(null_worker.stats.borrow().messages >= 39);
    assert_eq!(null_recorder.messages(), [b"null"; 32]);
    good.close().await;
    null_worker.close().await;
    drop(rx);
    source.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn native_serial_worker_reports_missing_values_and_recovers() {
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio_serial::{SerialPort, SerialStream};
    let (master, slave) = SerialStream::pair().unwrap();
    let port = slave.name().unwrap();
    drop(slave);
    let (tx, rx) = store();
    let device = Device {
        port,
        template: r"SPEED={speed}\n".into(),
        ..Default::default()
    };
    let worker = Worker::connect(device, rx, Monitor::default(), Recorder::default()).unwrap();
    time::timeout(Duration::from_secs(3), async {
        while !worker.stats.borrow().connected {
            assert!(!worker.finished(), "{:?}", worker.stats.borrow().error);
            yield_now().await;
        }
    })
    .await
    .unwrap();
    let mut reader = BufReader::new(master);
    for (speed, expected) in [
        (Some(42), b"SPEED=42\n".as_slice()),
        (None, b"SPEED=null\n".as_slice()),
        (Some(0), b"SPEED=0\n".as_slice()),
    ] {
        let mut frame = Snapshot::status(State::Streaming);
        frame.received = Some(std::time::Instant::now());
        if let Some(speed) = speed {
            frame.fields.insert(
                "speed".into(),
                Property {
                    kind: "uint64",
                    value: Value::Unsigned(speed),
                },
            );
        }
        tx.send_replace(frame.into());
        time::timeout(Duration::from_secs(1), async {
            let mut line = Vec::new();
            loop {
                line.clear();
                assert_ne!(reader.read_until(b'\n', &mut line).await.unwrap(), 0);
                if line == expected {
                    break;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("Did not receive {}", String::from_utf8_lossy(expected)));
    }
    worker.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn native_serial_action_commands_require_device_opt_in() {
    use tokio::io::AsyncWriteExt;
    use tokio_serial::{SerialPort, SerialStream};

    for enabled in [false, true] {
        let (mut master, slave) = SerialStream::pair().unwrap();
        let device = Device {
            port: slave.name().unwrap(),
            accept_game_actions: enabled,
            template: String::new(),
            ..Device::default()
        };
        let (_tx, frames) = store();
        let monitor = Monitor::default();
        let mut worker =
            Worker::connect(device, frames, monitor.clone(), Recorder::default()).unwrap();
        time::timeout(Duration::from_secs(3), async {
            worker.stats.wait_for(|s| s.connected).await.unwrap();
            drop(slave);
            master.write_all(b"ACT").await.unwrap();
            master.write_all(b"ION v_invoke_ping\r\n").await.unwrap();
            while monitor.received().is_empty() {
                time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            monitor.received(),
            ["RX Instrument panel: ACTION v_invoke_ping"]
        );
        assert_eq!(
            monitor
                .recent()
                .iter()
                .any(|line| { line == "Action v_invoke_ping: live game actions are unavailable" }),
            enabled
        );
        worker.close().await;
    }
}

#[tokio::test]
async fn unavailable_port_reports_failure_and_allows_a_new_connection() {
    let (_source, frames) = store();
    let log = Monitor::default();
    let device = Device {
        port: "nonexistent/scta-test-port".into(),
        template: "ping".into(),
        ..Device::default()
    };
    let failed = Worker::connect(device, frames.clone(), log.clone(), Recorder::default()).unwrap();
    let mut stats = failed.stats.clone();
    time::timeout(
        Duration::from_secs(5),
        stats.wait_for(|s| s.error.is_some()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!stats.borrow().connected);
    failed.close().await;
    let recorder = Recorder::default();
    let recovered = Worker::connect(
        Device {
            template: "ping".into(),
            ..Device::default()
        },
        frames,
        log,
        recorder.clone(),
    )
    .unwrap();
    let mut stats = recovered.stats.clone();
    time::timeout(Duration::from_secs(5), stats.wait_for(|s| s.messages > 0))
        .await
        .unwrap()
        .unwrap();
    recovered.close().await;
    assert_eq!(recorder.messages()[0], b"ping");
}

#[tokio::test(start_paused = true)]
async fn lifecycle_blocks_are_ordered_and_sent_only_once() {
    let (_tx, frames) = store();
    let recorder = Recorder::default();
    let device = Device {
        log_tx: false,
        after_open: r"HELLO={missing}\nSYNC\r\n".into(),
        before_close: r"RESET\n".into(),
        template: "DATA".into(),
        open_delay_ms: 1200,
        ..Device::default()
    };
    let monitor = Monitor::default();
    let mut worker = Worker::connect(device, frames, monitor.clone(), recorder.clone()).unwrap();
    worker.stats.wait_for(|s| s.connected).await.unwrap();
    time::advance(Duration::from_millis(1100)).await;
    yield_now().await;
    assert!(recorder.messages().is_empty());
    worker.stats.wait_for(|s| s.messages >= 3).await.unwrap();
    worker.request_stop();
    worker.close().await;
    let messages = recorder.messages();
    assert_eq!(messages.first().unwrap(), b"HELLO=null\nSYNC\r\n");
    assert!(messages[1..messages.len() - 1].iter().all(|m| m == b"DATA"));
    assert_eq!(messages.last().unwrap(), b"RESET\n");
    assert!(monitor.recent().iter().all(|line| !line.starts_with("TX ")));
    assert!(
        monitor
            .recent()
            .iter()
            .any(|line| line.starts_with("Connected to "))
    );
}

#[tokio::test]
async fn invalid_opening_output_never_starts_periodic_traffic() {
    let (tx, frames) = store();
    let mut frame = Snapshot::status(State::Streaming);
    frame.received = Some(std::time::Instant::now());
    frame.fields.insert(
        "large".into(),
        Property {
            kind: "string",
            value: Value::Text("x".repeat(65537)),
        },
    );
    tx.send_replace(frame.into());
    let recorder = Recorder::default();
    let device = Device {
        after_open: "{large}".into(),
        template: "DATA".into(),
        ..Default::default()
    };
    let worker = Worker::connect(device, frames, Monitor::default(), recorder.clone()).unwrap();
    let mut stats = worker.stats.clone();
    time::timeout(
        Duration::from_secs(2),
        stats.wait_for(|s| s.retry_in.is_some()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        stats
            .borrow()
            .error
            .as_ref()
            .unwrap()
            .contains("After port opens")
    );
    assert_eq!(stats.borrow().opening_messages, 0);
    assert!(recorder.messages().is_empty());
    worker.close().await;
}

#[tokio::test]
async fn retries_can_be_cancelled_or_disabled() {
    for auto_reconnect in [true, false] {
        let (_tx, frames) = store();
        let device = Device {
            port: "nonexistent/scta-test-port".into(),
            auto_reconnect,
            before_close: "RESET".into(),
            ..Device::default()
        };
        let mut worker =
            Worker::connect(device, frames, Monitor::default(), Recorder::default()).unwrap();
        let mut stats = worker.stats.clone();
        time::timeout(
            Duration::from_secs(5),
            stats.wait_for(|s| s.error.is_some() && s.retry_in.is_some() == auto_reconnect),
        )
        .await
        .unwrap()
        .unwrap();
        if auto_reconnect {
            worker.request_stop();
        } else {
            time::timeout(Duration::from_secs(1), async {
                while stats.changed().await.is_ok() {}
            })
            .await
            .unwrap();
        }
        time::timeout(Duration::from_millis(500), worker.close())
            .await
            .unwrap();
        assert_eq!(stats.borrow().messages, 0);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn unplug_while_idle_then_reopen_the_same_path() {
    use std::{fs, os::unix::fs::symlink};
    use tokio::io::AsyncReadExt;
    use tokio_serial::{SerialPort, SerialStream};
    let dir = tempfile::tempdir().unwrap();
    let port = dir.path().join("uno");
    let (mut first, slave) = SerialStream::pair().unwrap();
    symlink(slave.name().unwrap(), &port).unwrap();
    drop(slave);
    let (tx, frames) = store();
    let device = Device {
        port: port.to_str().unwrap().into(),
        template: "{speed|}".into(),
        frequency_hz: 1,
        after_open: r"INIT\n".into(),
        before_close: r"RESET\n".into(),
        ..Device::default()
    };
    let worker = Worker::connect(device, frames, Monitor::default(), Recorder::default()).unwrap();
    let mut stats = worker.stats.clone();
    time::timeout(Duration::from_secs(8), async {
        let mut init = [0; 5];
        stats.wait_for(|s| s.connected).await.unwrap();
        first.read_exact(&mut init).await.unwrap();
        assert_eq!(&init, b"INIT\n");
        fs::remove_file(&port).unwrap();
        drop(first);
        stats.wait_for(|s| s.retry_in.is_some()).await.unwrap();
        assert_eq!(stats.borrow().messages, 1);
        let (mut second, slave) = SerialStream::pair().unwrap();
        symlink(slave.name().unwrap(), &port).unwrap();
        drop(slave);
        stats.wait_for(|s| s.connected).await.unwrap();
        second.read_exact(&mut init).await.unwrap();
        assert_eq!(&init, b"INIT\n");
        let mut frame = Snapshot::status(State::Streaming);
        frame.received = Some(std::time::Instant::now());
        frame.fields.insert(
            "speed".into(),
            Property {
                kind: "uint64",
                value: Value::Unsigned(42),
            },
        );
        tx.send_replace(frame.into());
        let mut data = [0; 2];
        second.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"42");
        worker.close().await;
        let mut reset = [0; 6];
        second.read_exact(&mut reset).await.unwrap();
        assert_eq!(&reset, b"RESET\n");
        assert_eq!(stats.borrow().messages, 4);
    })
    .await
    .unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn each_replug_writes_the_delayed_opening_before_periodic_data() {
    use std::{fs, os::unix::fs::symlink};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_serial::{SerialPort, SerialStream};

    let dir = tempfile::tempdir().unwrap();
    let port = dir.path().join("device");
    let (_tx, frames) = store();
    let (first, slave) = SerialStream::pair().unwrap();
    symlink(slave.name().unwrap(), &port).unwrap();
    drop(slave);
    let device = Device {
        port: port.to_str().unwrap().into(),
        after_open: r"command=start\n".into(),
        ready_line: "READY".into(),
        accept_game_actions: true,
        template: r"DATA\n".into(),
        open_delay_ms: 80,
        ..Default::default()
    };
    let monitor = Monitor::default();
    let mut worker = Worker::connect(device, frames, monitor.clone(), Recorder::default()).unwrap();
    time::timeout(Duration::from_secs(15), async {
        let mut master = first;
        for connection in 1..=3 {
            worker.stats.wait_for(|s| s.connected).await.unwrap();
            if connection > 1 {
                master.write_all(b"NOT READY\n").await.unwrap();
                assert!(
                    time::timeout(Duration::from_millis(150), master.read_u8())
                        .await
                        .is_err()
                );
            }
            master.write_all(b"REA").await.unwrap();
            master.write_all(b"DY\r\nREADY\n").await.unwrap();
            let mut opening = [0; 14];
            master.read_exact(&mut opening).await.unwrap();
            assert_eq!(&opening, b"command=start\n");
            master.write_all(b"READY\nACTION emote\n").await.unwrap();
            let mut data = [0; 10];
            master.read_exact(&mut data).await.unwrap();
            assert_eq!(&data, b"DATA\nDATA\n");
            while monitor
                .recent()
                .iter()
                .filter(|line| line.as_str() == "Action emote: live game actions are unavailable")
                .count()
                < connection as usize
            {
                time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(worker.stats.borrow().opening_messages, connection);
            if connection < 3 {
                fs::remove_file(&port).unwrap();
                drop(master);
                worker
                    .stats
                    .wait_for(|s| s.retry_in.is_some())
                    .await
                    .unwrap();
                let (next, slave) = SerialStream::pair().unwrap();
                symlink(slave.name().unwrap(), &port).unwrap();
                drop(slave);
                master = next;
            }
        }
        worker.close().await;
    })
    .await
    .unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn simultaneous_serial_devices_have_independent_rx_tx_and_recovery() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_serial::{SerialPort, SerialStream};
    let (_source, frames) = store();
    let open = |name: &str, open_delay_ms, template: &str| {
        let (master, slave) = SerialStream::pair().unwrap();
        let device = Device {
            name: name.into(),
            port: slave.name().unwrap(),
            open_delay_ms,
            template: template.into(),
            ..Device::default()
        };
        let monitor = Monitor::default();
        let worker =
            Worker::connect(device, frames.clone(), monitor.clone(), Recorder::default()).unwrap();
        (master, worker, monitor)
    };
    time::timeout(Duration::from_secs(8), async {
        let (mut a, mut alpha, a_log) = open("A", 3000, "A");
        let (mut b, mut beta, b_log) = open("B", 0, "B");
        alpha.stats.wait_for(|s| s.connected).await.unwrap();
        beta.stats.wait_for(|s| s.connected).await.unwrap();
        a.write_all(b"REA").await.unwrap();
        a.write_all(b"DY\r\n").await.unwrap();
        b.write_all(b"B online").await.unwrap();
        while b_log.received().is_empty() || a_log.received().is_empty() {
            time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(alpha.stats.borrow().messages, 0);
        assert_eq!(alpha.stats.borrow().received_bytes, 7);
        assert_eq!(a_log.received(), ["RX A: READY"]);
        assert_eq!(b_log.received(), ["RX B: B online"]);
        assert_eq!(a.read_u8().await.unwrap(), b'A');
        assert_eq!(b.read_u8().await.unwrap(), b'B');
        drop(a);
        alpha
            .stats
            .wait_for(|s| s.retry_in.is_some())
            .await
            .unwrap();
        let previous = beta.stats.borrow().messages;
        b.write_all(b"STILL HERE\n").await.unwrap();
        beta.stats
            .wait_for(|s| s.messages > previous && s.received_bytes == 19)
            .await
            .unwrap();
        assert_eq!(b_log.received(), ["RX B: STILL HERE", "RX B: B online"]);
        assert_eq!(a_log.received(), ["RX A: READY"]);
        alpha.close().await;
        assert!(beta.stats.borrow().connected);
        beta.close().await;
    })
    .await
    .unwrap();
}
