//! One periodic writer per connected device. No outbound backlog.
use anyhow::{Context, Result};
use scta_core::{
    Monitor, Receiver,
    config::{Device, MOCK_PORT},
};
use scta_expressions::Template;
use std::{
    collections::VecDeque,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context as TaskContext, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::{oneshot, watch},
    task::JoinHandle,
    time::{self, MissedTickBehavior},
};
use tokio_serial::SerialPortBuilderExt;

pub fn ports() -> Result<Vec<String>> {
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
    pub messages: u64,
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
        device.validate()?;
        let template = Template::parse(&device.template)?;
        let (stats_tx, stats) = watch::channel(Stats::default());
        let (stop, mut stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let run = async {
                let output: Box<dyn AsyncWrite + Send + Unpin> = if device.port == MOCK_PORT {
                    Box::new(recorder)
                } else {
                    let port = device.port.clone();
                    let baud = device.baud_rate;
                    let stream = tokio::task::spawn_blocking(move || {
                        tokio_serial::new(port, baud).open_native_async()
                    })
                    .await??;
                    Box::new(stream)
                };
                stats_tx.send_modify(|s| s.connected = true);
                monitor.push(format!("Connected to {}", device.port));
                transmit(output, &device, template, frames, &stats_tx, &monitor).await
            };
            let error = tokio::select! {biased; _=&mut stopped=>None, result=run=>result.err().map(|e|format!("{e:#}"))};
            if let Some(msg) = &error {
                monitor.push(format!("Serial error: {msg}"));
            }
            monitor.push(format!("Disconnected from {}", device.port));
            stats_tx.send_modify(|s| {
                s.connected = false;
                s.error = error;
            });
        });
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

async fn transmit(
    mut output: impl AsyncWrite + Unpin,
    device: &Device,
    template: Template,
    frames: Receiver,
    stats: &watch::Sender<Stats>,
    monitor: &Monitor,
) -> Result<()> {
    let mut ticks = time::interval(Duration::from_secs_f64(
        1.0 / f64::from(device.frequency_hz),
    ));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut previous_error = None;
    loop {
        ticks.tick().await;
        let snapshot = frames.borrow().clone();
        let result = template.render(&snapshot);
        match result {
            Ok(message) => {
                previous_error = None;
                if message.is_empty() {
                    continue;
                }
                time::timeout(Duration::from_secs(2), output.write_all(message.as_bytes()))
                    .await
                    .context("Serial write timed out")??;
                stats.send_modify(|s| {
                    s.messages += 1;
                    s.bytes += message.len() as u64;
                });
                monitor.push(format!(
                    "TX {}: {}",
                    device.name,
                    message
                        .chars()
                        .take(256)
                        .flat_map(char::escape_default)
                        .collect::<String>()
                ));
            }
            Err(e) => {
                let text = e.to_string();
                if previous_error.as_ref() != Some(&text) {
                    monitor.push(format!("Skipped {}: {text}", device.name));
                    previous_error = Some(text);
                }
            }
        }
    }
}
