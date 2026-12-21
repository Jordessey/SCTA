//! One periodic writer per connected device. No outbound backlog.
mod commands;
mod receive;

use anyhow::{Context, Result};
use scta_core::{
    Monitor, Receiver,
    config::{Device, MOCK_PORT},
};
use scta_expressions::Template;
use scta_telemetry::GameActions;
use std::{
    collections::VecDeque,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context as TaskContext, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{broadcast, oneshot, watch},
    task::{JoinHandle, JoinSet},
    time::{self, MissedTickBehavior},
};
use tokio_serial::{SerialPort, SerialPortBuilderExt, SerialStream};

pub fn ports() -> Result<Vec<String>> {
    // The Linux backend without libudev expects sysfs to be mounted.
    #[cfg(target_os = "linux")]
    std::fs::read_dir("/sys/class/tty")
        .context("Serial discovery needs /sys/class/tty; enter a port path manually")?;
    let mut ports: Vec<_> = tokio_serial::available_ports()?
        .into_iter()
        .map(|p| p.port_name)
        .collect();
    ports.sort();
    Ok(ports)
}

#[derive(Clone, Default)]
pub struct Recorder(Arc<Mutex<VecDeque<Vec<u8>>>>);
impl Recorder {
    pub fn messages(&self) -> Vec<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}
impl AsyncWrite for Recorder {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut frames = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if frames.len() == 32 {
            frames.pop_front();
        }
        frames.push_back(buf.to_vec());
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub connected: bool,
    pub retry_in: Option<Duration>,
    pub received_bytes: u64,
    pub messages: u64,
    pub opening_messages: u64,
    pub bytes: u64,
    pub error: Option<String>,
}

pub struct Worker {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    pub stats: watch::Receiver<Stats>,
}
impl Worker {
    pub fn connect(
        device: Device,
        frames: Receiver,
        monitor: Monitor,
        recorder: Recorder,
    ) -> Result<Self> {
        Self::connect_with_actions(device, frames, monitor, recorder, None)
    }

    pub fn connect_with_actions(
        device: Device,
        frames: Receiver,
        monitor: Monitor,
        recorder: Recorder,
        actions: Option<GameActions>,
    ) -> Result<Self> {
        device.validate()?;
        let (stats_tx, stats) = watch::channel(Stats::default());
        let session = Session {
            after_open: Template::parse(&device.after_open).context("After port opens")?,
            periodic: Template::parse(&device.template).context("Periodic message")?,
            before_close: Template::parse(&device.before_close)
                .context("Before SCTA disconnects")?,
            device,
            frames,
            monitor,
            stats: stats_tx,
            actions,
        };
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(session.run(recorder, stopped));
        Ok(Self {
            stop: Some(stop),
            task,
            stats,
        })
    }
    pub fn finished(&self) -> bool {
        self.task.is_finished()
    }
    pub fn request_stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
    pub async fn close(mut self) {
        self.request_stop();
        let _ = self.task.await;
    }
}

enum Output {
    Native(SerialStream),
    Mock(Recorder),
}

impl Output {
    async fn open(device: &Device, recorder: &Recorder) -> Result<Self> {
        if device.port == MOCK_PORT {
            return Ok(Self::Mock(recorder.clone()));
        }
        let port = device.port.clone();
        let baud = device.baud_rate;
        let stream =
            tokio::task::spawn_blocking(move || tokio_serial::new(port, baud).open_native_async())
                .await??;
        Ok(Self::Native(stream))
    }

    fn writer(&mut self) -> &mut (dyn AsyncWrite + Send + Unpin) {
        match self {
            Self::Native(stream) => stream,
            Self::Mock(recorder) => recorder,
        }
    }

    // Keep an asynchronous read pending to notice unplug even when no template can render.
    async fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Native(stream) => stream.read(buffer).await,
            Self::Mock(_) => std::future::pending().await,
        }
    }

    async fn drain(&mut self) -> Result<()> {
        if let Self::Native(stream) = self {
            // Wait for the current OS write and outgoing driver queue without blocking
            // the runtime in a synchronous tcdrain/FlushFileBuffers call.
            stream.writable().await?;
            while stream.bytes_to_write()? > 0 {
                time::sleep(Duration::from_millis(10)).await;
            }
        }
        Ok(())
    }
}

const IO_TIMEOUT: Duration = Duration::from_secs(2);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);

struct Session {
    device: Device,
    frames: Receiver,
    monitor: Monitor,
    stats: watch::Sender<Stats>,
    after_open: Template,
    periodic: Template,
    before_close: Template,
    actions: Option<GameActions>,
}

impl Session {
    async fn run(self, recorder: Recorder, mut stop: oneshot::Receiver<()>) {
        let mut delay = FIRST_RETRY;
        loop {
            self.stats.send_modify(|s| s.retry_in = None);
            let opened = tokio::select! {
                biased;
                _ = &mut stop => break,
                result = Output::open(&self.device, &recorder) => result,
            };
            let error = match opened {
                Ok(mut output) => {
                    self.stats.send_modify(|s| {
                        s.connected = true;
                        s.error = None;
                    });
                    self.monitor
                        .push(format!("Connected to {}", self.device.port));
                    delay = FIRST_RETRY;
                    match self.connected(&mut output, &mut stop).await {
                        Ok(()) => {
                            if let Err(error) = self.goodbye(&mut output).await {
                                self.report_error(&error);
                            }
                            break;
                        }
                        Err(error) => error,
                    }
                }
                Err(error) => error,
            };
            self.report_error(&error);
            if !self.device.auto_reconnect {
                break;
            }
            self.stats.send_modify(|s| s.retry_in = Some(delay));
            self.monitor.push(format!(
                "Retrying {} in {} s",
                self.device.port,
                delay.as_secs()
            ));
            tokio::select! {
                biased;
                _ = &mut stop => break,
                _ = time::sleep(delay) => {}
            }
            delay = (delay * 2).min(MAX_RETRY);
        }
        self.stats.send_modify(|s| {
            s.connected = false;
            s.retry_in = None;
        });
        self.monitor
            .push(format!("Disconnected from {}", self.device.port));
    }

    fn report_error(&self, error: &anyhow::Error) {
        self.monitor
            .push(format!("Serial error on {}: {error:#}", self.device.port));
        self.stats.send_modify(|s| {
            s.connected = false;
            s.error = Some(format!("{error:#}"));
        });
    }

    async fn connected(&self, output: &mut Output, stop: &mut oneshot::Receiver<()>) -> Result<()> {
        let mut lines = receive::Lines::new(&self.monitor, &self.device.name);
        let result = self.exchange(output, stop, &mut lines).await;
        lines.flush_partial();
        result
    }

    async fn exchange(
        &self,
        output: &mut Output,
        stop: &mut oneshot::Receiver<()>,
        lines: &mut receive::Lines<'_>,
    ) -> Result<()> {
        let boot = time::sleep(Duration::from_millis(self.device.open_delay_ms.into()));
        let idle = time::sleep(Duration::ZERO);
        tokio::pin!(boot, idle);
        let mut delay_elapsed = self.device.open_delay_ms == 0;
        let mut ready = self.device.ready_line.is_empty() || matches!(output, Output::Mock(_));
        let mut started = false;
        if !ready {
            self.monitor.push(format!(
                "Waiting for {} to send {:?}",
                self.device.name, self.device.ready_line
            ));
        }
        let mut ticks = time::interval(Duration::from_secs_f64(
            1.0 / f64::from(self.device.frequency_hz),
        ));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut last_error = None;
        let mut buffer = [0; 512];
        let mut actions = JoinSet::new();
        let mut events = None;
        loop {
            if !started && delay_elapsed && ready {
                self.send_opening(output).await?;
                started = true;
                if !self.device.game_events.is_empty() {
                    events = self
                        .actions
                        .as_ref()
                        .and_then(GameActions::subscribe_events);
                }
                ticks.reset_immediately();
            }
            // A slow port can have a TX tick ready after every write. Fair selection
            // gives incoming diagnostics a turn even at that throughput limit.
            tokio::select! {
                _ = &mut *stop => return Ok(()),
                _ = &mut boot, if !delay_elapsed => delay_elapsed = true,
                _ = &mut idle, if lines.pending() => lines.flush_partial(),
                _ = actions.join_next(), if !actions.is_empty() => {}
                event = async { events.as_mut().expect("event subscription").recv().await }, if events.is_some() => {
                    match event {
                        Ok(kind) if self.device.game_events.contains(kind.as_str_name()) => {
                            let message = format!("EVENT {}\n", kind.as_str_name());
                            self.write(output, &message, "game event").await?;
                        }
                        Ok(_) => {}
                        Err(broadcast::error::RecvError::Lagged(count)) => {
                            self.monitor.push(format!("{} missed {count} game events", self.device.name));
                        }
                        Err(broadcast::error::RecvError::Closed) => events = None,
                    }
                }
                _ = ticks.tick(), if started => {
                    let frame = self.frames.borrow().clone();
                    match self.periodic.render(&frame) {
                        Ok(text) => {
                            last_error = None;
                            self.write(output, &text, "periodic").await?;
                        }
                        Err(error) => {
                            let message = error.to_string();
                            if last_error.as_ref() != Some(&message) {
                                self.monitor.push(format!("Skipped {}: {message}", self.device.name));
                                last_error = Some(message);
                            }
                        }
                    }
                }
                result = output.read(&mut buffer) => {
                    let count = result.context("Serial read failed")?;
                    anyhow::ensure!(count != 0, "Serial port closed");
                    self.stats.send_modify(|s| s.received_bytes += count as u64);
                    lines.feed(&buffer[..count], |line| {
                        if !ready && line == self.device.ready_line {
                            ready = true;
                        }
                        if started && self.device.accept_game_actions {
                            commands::dispatch(line, self.actions.as_ref(), &self.monitor, &mut actions);
                        }
                    });
                    idle.as_mut().reset(time::Instant::now() + Duration::from_millis(250));
                }
            }
        }
    }

    async fn goodbye(&self, output: &mut Output) -> Result<()> {
        let frame = self.frames.borrow().clone();
        match self.before_close.render(&frame) {
            Ok(text) => self.write(output, &text, "before close").await?,
            Err(error) => self.monitor.push(format!("Skipped before close: {error}")),
        }
        time::timeout(IO_TIMEOUT, output.drain())
            .await
            .context("Serial drain timed out")?
    }

    async fn send_opening(&self, output: &mut Output) -> Result<()> {
        let text = self
            .after_open
            .render(&self.frames.borrow())
            .context("Rendering After port opens")?;
        if !text.is_empty() {
            self.write(output, &text, "after open")
                .await
                .context("Writing After port opens")?;
            self.stats.send_modify(|stats| stats.opening_messages += 1);
        }
        Ok(())
    }

    async fn write(&self, output: &mut Output, text: &str, label: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        time::timeout(IO_TIMEOUT, output.writer().write_all(text.as_bytes()))
            .await
            .context("Serial write timed out")??;
        self.stats.send_modify(|s| {
            s.messages += 1;
            s.bytes += text.len() as u64;
        });
        if !self.device.log_tx {
            return Ok(());
        }
        let preview: String = text
            .chars()
            .take(256)
            .flat_map(char::escape_default)
            .collect();
        self.monitor
            .push(format!("TX {} ({label}): {preview}", self.device.name));
        Ok(())
    }
}
