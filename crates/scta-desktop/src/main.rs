#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use eframe::egui::{self, Color32, RichText};
use scta_core::{
    Monitor, Receiver, Snapshot, State,
    config::{Config, MOCK_PORT, Source},
    store,
};
use scta_expressions::Template;
use scta_serial::{Recorder, Worker};
use std::{net::SocketAddr, path::PathBuf, time::Duration};
use tokio::{runtime::Builder, sync::oneshot, task::JoinHandle};

fn main() -> eframe::Result {
    tracing_subscriber::fmt().with_target(false).init();
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let _entered = runtime.enter();
    eframe::run_native(
        "Star Citizen Telemetry Agent",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([870., 660.])
                .with_min_inner_size([540., 450.]),
            ..Default::default()
        },
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(App::new()))
        }),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Telemetry,
    Serial,
    Diagnostics,
}
struct App {
    config: Config,
    path: Option<PathBuf>,
    address: String,
    secret: String,
    active_source: Source,
    frames: Receiver,
    source_task: Option<JoinHandle<()>>,
    monitor: Monitor,
    worker: Option<Worker>,
    compiled: Result<Template, String>,
    ports: Vec<String>,
    scan: Option<oneshot::Receiver<Result<Vec<String>, String>>>,
    tab: Tab,
    search: String,
    notice: String,
}

impl App {
    fn new() -> Self {
        let monitor = Monitor::default();
        let path = Config::path().map_err(|e| monitor.push(e.to_string())).ok();
        let mut notice = String::new();
        let config = match path.as_deref().map(Config::load).transpose() {
            Ok(config) => config.unwrap_or_default(),
            Err(error) => {
                notice = format!(
                    "Could not read settings: {error}. Save settings explicitly to replace the file."
                );
                monitor.push(&notice);
                Config::default()
            }
        };
        let compiled = Template::parse(&config.devices[0].template).map_err(|e| e.to_string());
        let (tx, frames) = store();
        let active_source = config.source;
        let task = match active_source {
            Source::Simulated => Some(tokio::spawn(scta_telemetry::simulate(tx))),
            Source::Live => {
                tx.send_replace(
                    Snapshot::status(State::Disconnected(
                        "Enter the game passphrase and apply".into(),
                    ))
                    .into(),
                );
                None
            }
        };
        let mut app = Self {
            address: config.address.to_string(),
            config,
            path,
            secret: String::new(),
            active_source,
            frames,
            source_task: task,
            monitor,
            worker: None,
            compiled,
            ports: vec![],
            scan: None,
            tab: Tab::Telemetry,
            search: String::new(),
            notice,
        };
        app.scan_ports();
        app
    }
    fn scan_ports(&mut self) {
        let (tx, rx) = oneshot::channel();
        self.scan = Some(rx);
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(scta_serial::ports().map_err(|e| e.to_string()));
        });
    }
    fn apply_source(&mut self) {
        let Ok(address) = self.address.parse::<SocketAddr>() else {
            self.notice = "Enter an IP address and port, for example 127.0.0.1:2942".into();
            return;
        };
        if let Some(task) = self.source_task.take() {
            task.abort();
        }
        let (tx, rx) = store();
        self.frames = rx;
        self.config.address = address;
        self.active_source = self.config.source;
        self.source_task = Some(match self.active_source {
            Source::Live => tokio::spawn(scta_telemetry::live(
                address,
                self.secret.clone(),
                tx,
                self.monitor.clone(),
            )),
            Source::Simulated => tokio::spawn(scta_telemetry::simulate(tx)),
        });
        self.notice.clear();
    }
    fn source_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Telemetry source");
        let busy = self.worker.as_ref().is_some_and(|w| !w.finished());
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.config.source, Source::Simulated, "Simulator");
                ui.selectable_value(&mut self.config.source, Source::Live, "Live game");
            });
            if self.config.source == Source::Live {
                egui::Grid::new("endpoint").show(ui, |ui| {
                    ui.label("Game address");
                    ui.text_edit_singleline(&mut self.address);
                    ui.end_row();
                    ui.label("Game passphrase");
                    ui.add(egui::TextEdit::singleline(&mut self.secret).password(true));
                    ui.end_row();
                });
                ui.small("Use the passphrase from the game’s telemetry options.");
            }
            if ui.button("Apply source").clicked() {
                self.apply_source();
            }
        });
        if busy {
            ui.small("Disconnect serial output to change the telemetry source.");
        }
        ui.separator();
        ui.heading("Properties");
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.text_edit_singleline(&mut self.search);
        });
        let frame = self.frames.borrow().clone();
        let filtered: Vec<_> = frame
            .fields
            .iter()
            .filter(|(k, _)| k.contains(self.search.trim()))
            .collect();
        ui.label(format!(
            "{} fields  ·  Click a path to copy it",
            filtered.len()
        ));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 20., filtered.len(), |ui, range| {
                for (key, prop) in &filtered[range] {
                    ui.horizontal(|ui| {
                        if ui.link(key.as_str()).clicked() {
                            ui.ctx().copy_text((*key).clone());
                        }
                        ui.weak(prop.kind);
                        ui.monospace(prop.value.to_string());
                    });
                }
            });
    }
    fn serial_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Serial output");
        let busy = self.worker.as_ref().is_some_and(|w| !w.finished());
        ui.add_enabled_ui(!busy, |ui| {
            let device = &mut self.config.devices[0];
            egui::Grid::new("device").spacing([18., 7.]).show(ui, |ui| {
                ui.label("Device name");
                ui.text_edit_singleline(&mut device.name);
                ui.end_row();
                ui.label("Port");
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut device.port);
                    egui::ComboBox::from_id_salt("ports")
                        .selected_text("Select port")
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut device.port,
                                MOCK_PORT.to_owned(),
                                "Mock recorder",
                            );
                            for p in &self.ports {
                                ui.selectable_value(&mut device.port, p.clone(), p);
                            }
                        });
                });
                ui.end_row();
                ui.label("Baud rate");
                ui.add(egui::DragValue::new(&mut device.baud_rate).range(1..=u32::MAX));
                ui.end_row();
                ui.label("After opening, wait");
                ui.add(egui::DragValue::new(&mut device.open_delay_ms).range(0..=30000).suffix(" ms"))
                    .on_hover_text("Allows a board that resets on serial open to finish booting.");
                ui.end_row();
                ui.label("Transmission rate");
                ui.add(
                    egui::DragValue::new(&mut device.frequency_hz)
                        .range(1..=60)
                        .suffix(" Hz"),
                );
                ui.end_row();
            });
            ui.checkbox(&mut device.auto_reconnect, "Automatically reconnect to this port");
            egui::CollapsingHeader::new("Connection messages").show(ui, |ui| {
                for (label, block) in [
                    ("After port opens", &mut device.after_open),
                    ("Before SCTA disconnects", &mut device.before_close),
                ] {
                    ui.label(label);
                    ui.add(egui::TextEdit::multiline(block).code_editor().desired_rows(2).desired_width(f32::INFINITY));
                }
                ui.small("Each optional block is sent once. Include any line endings your device expects.");
            });
            if ui
                .add_enabled(self.scan.is_none(), egui::Button::new("Refresh ports"))
                .clicked()
            {
                self.scan_ports();
            }
            ui.separator();
            ui.label("Message template");
            let template = &mut self.config.devices[0].template;
            if ui
                .add(
                    egui::TextEdit::multiline(template)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(2),
                )
                .changed()
            {
                self.compiled = Template::parse(template).map_err(|e| e.to_string());
            }
        });
        ui.label("Preview");
        let preview = self
            .compiled
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|t| t.render(&self.frames.borrow()).map_err(|e| e.to_string()));
        match preview {
            Ok(text) => {
                ui.monospace(text.escape_default().take(320).collect::<String>());
                ui.monospace(
                    text.bytes()
                        .take(96)
                        .map(|b| format!("{b:02X}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                ui.small(format!(
                    "{} bytes per message · {} bytes/s at the configured rate",
                    text.len(),
                    text.len() * self.config.devices[0].frequency_hz as usize
                ));
            }
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
        }
        ui.separator();
        if busy {
            if ui.button("Disconnect serial").clicked()
                && let Some(w) = self.worker.as_mut()
            {
                w.request_stop();
            }
        } else if ui
            .add_enabled(self.compiled.is_ok(), egui::Button::new("Connect serial"))
            .clicked()
        {
            match Worker::connect(
                self.config.devices[0].clone(),
                self.frames.clone(),
                self.monitor.clone(),
                Recorder::default(),
            ) {
                Ok(w) => self.worker = Some(w),
                Err(e) => self.notice = format!("{e:#}"),
            }
        }
        if let Some(w) = &self.worker {
            let s = w.stats.borrow();
            ui.label(format!(
                "{}  ·  {} messages  ·  {} bytes",
                if let Some(delay) = s.retry_in {
                    format!("Waiting to reconnect ({} s interval)", delay.as_secs())
                } else if s.connected {
                    "Connected".into()
                } else if w.finished() {
                    "Disconnected".into()
                } else {
                    "Opening".into()
                },
                s.messages,
                s.bytes
            ));
            if let Some(e) = &s.error {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
        }
        ui.separator();
        ui.label("Recent traffic and events");
        for entry in self.monitor.recent().iter().take(4) {
            ui.monospace(entry);
        }
    }
    fn save(&mut self) {
        let result = (|| {
            self.config.address = self
                .address
                .parse()
                .map_err(|_| "Invalid game address".to_owned())?;
            let path = self
                .path
                .as_ref()
                .ok_or("Configuration directory unavailable")?;
            self.config.save(path).map_err(|e| e.to_string())?;
            Ok::<_, String>(format!("Saved {}", path.display()))
        })();
        self.notice = result.unwrap_or_else(|e| e);
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(scan) = &mut self.scan {
            match scan.try_recv() {
                Ok(result) => {
                    match result {
                        Ok(p) => self.ports = p,
                        Err(e) => self.monitor.push(format!("Port discovery: {e}")),
                    };
                    self.scan = None;
                }
                Err(oneshot::error::TryRecvError::Closed) => self.scan = None,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(match self.active_source {
                    Source::Simulated => "SIMULATED",
                    Source::Live => "LIVE GAME",
                });
                let frame = self.frames.borrow().clone();
                let status = match &frame.state {
                    State::Connecting => "Connecting".into(),
                    State::Disconnected(e) => format!("Disconnected · {e}"),
                    State::Streaming if frame.fresh() => "Receiving".into(),
                    State::Streaming => "Stale".into(),
                };
                ui.label(status);
                if let Some(hz) = frame.hz {
                    ui.label(format!("{hz:.1} Hz input"));
                }
                if let Some(at) = frame.received {
                    ui.label(format!("{} ms since update", at.elapsed().as_millis()));
                }
            });
            ui.horizontal(|ui| {
                for (tab, title) in [
                    (Tab::Telemetry, "Telemetry"),
                    (Tab::Serial, "Serial device"),
                    (Tab::Diagnostics, "Diagnostics"),
                ] {
                    ui.selectable_value(&mut self.tab, tab, title);
                }
                if ui.button("Save settings").clicked() {
                    self.save();
                }
            });
            if !self.notice.is_empty() {
                ui.label(RichText::new(&self.notice).italics());
            }
        });
        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Telemetry => self.source_panel(ui),
            Tab::Serial => {
                egui::ScrollArea::vertical().show(ui, |ui| self.serial_panel(ui));
            }
            Tab::Diagnostics => {
                ui.heading("Recent events");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in self.monitor.recent() {
                        ui.monospace(entry);
                    }
                });
            }
        });
        if !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(w) = self.worker.take() {
            tokio::runtime::Handle::current().block_on(w.close());
        }
        if let Some(t) = self.source_task.take() {
            t.abort();
        }
    }
}
