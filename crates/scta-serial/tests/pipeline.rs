use scta_core::{Monitor, config::Device, store};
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
        template: r"G={sim.gear};X={absent|NA}\r\n".into(),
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
    assert_eq!(recorder.messages(), [b"G=false;X=NA\r\n"]);
    time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert_eq!(recorder.messages().len(), 2);
    w.close().await;
    time::advance(Duration::from_secs(1)).await;
    yield_now().await;
    assert_eq!(recorder.messages().len(), 2);
    let mut other = device.clone();
    other.template = "{missing}".into();
    let log = Monitor::default();
    let bad = Worker::connect(other, rx.clone(), log.clone(), recorder.clone()).unwrap();
    let good = Worker::connect(device, rx.clone(), log.clone(), recorder.clone()).unwrap();
    for _ in 0..40 {
        time::advance(Duration::from_millis(100)).await;
        yield_now().await;
    }
    assert_eq!(recorder.messages().len(), 32);
    assert!(good.stats.borrow().messages >= 39);
    assert_eq!(bad.stats.borrow().messages, 0);
    assert!(log.recent().iter().any(|s| s.starts_with("Skipped ")));
    good.close().await;
    bad.close().await;
    drop(rx);
    source.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn native_serial_worker_writes_to_a_pseudoterminal() {
    use tokio::io::AsyncReadExt;
    use tokio_serial::{SerialPort, SerialStream};
    let (mut master, slave) = SerialStream::pair().unwrap();
    let port = slave.name().unwrap();
    drop(slave);
    let (_tx, rx) = store();
    let device = Device {
        port,
        template: r"A\nB".into(),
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
    let mut bytes = [0; 3];
    time::timeout(Duration::from_secs(1), master.read_exact(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&bytes, b"A\nB");
    worker.close().await;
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
