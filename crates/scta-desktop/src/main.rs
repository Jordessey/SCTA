#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod device;
use device::{DeviceAction, DevicePanel};
use eframe::egui::{self, RichText};
use scta_core::{
    Monitor, Receiver, Snapshot, State,
    config::{Config, Device, MOCK_PORT, Source},
    store,
};
use scta_telemetry::GameActions;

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
    Actions,
    Serial,
    Diagnostics,
}
struct App {
    source: Source,
    path: Option<PathBuf>,
    address: String,
    secret: String,
    active_source: Source,
    frames: Receiver,
    source_task: Option<JoinHandle<()>>,
    actions: Option<GameActions>,
    monitor: Monitor,
    devices: Vec<DevicePanel>,
    selected: usize,
    next_id: usize,
    device_diagnostics: bool,
    rx_only: bool,
    ports: Vec<String>,
    scan: Option<oneshot::Receiver<Result<Vec<String>, String>>>,
    tab: Tab,
    search: String,
    action_search: String,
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
        let devices: Vec<_> = config
            .devices
            .into_iter()
            .enumerate()
            .map(|(i, d)| DevicePanel::new(i + 1, d))
            .collect();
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
            source: config.source,
            path,
            secret: String::new(),
            active_source,
            frames,
            source_task: task,
            actions: None,
            monitor,
            next_id: devices.len() + 1,
            devices,
            selected: 0,
            device_diagnostics: true,
            rx_only: false,
            ports: vec![],
            scan: None,
            tab: Tab::Telemetry,
            search: String::new(),
            action_search: String::new(),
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

        self.active_source = self.source;
        let (task, actions) = match self.active_source {
            Source::Live => {
                let (task, actions) = scta_telemetry::start_live(
                    address,
                    self.secret.clone(),
                    tx,
                    self.monitor.clone(),
                );
                (task, Some(actions))
            }
            Source::Simulated => (tokio::spawn(scta_telemetry::simulate(tx)), None),
        };
        self.source_task = Some(task);
        self.actions = actions;
        self.notice.clear();
    }
    fn actions_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Game actions");
        let Some(game) = &self.actions else {
            ui.label("Connect to the live game to see available actions.");
            return;
        };
        let actions = match game.catalog() {
            Ok(actions) => actions,
            Err(reason) => {
                ui.label(reason.as_ref());
                ui.small("Enable Game Telemetry Actions in Star Citizen’s telemetry options.");
                return;
            }
        };
        if actions.is_empty() {
            ui.label("The game reported no triggerable actions.");
            ui.small("Enable Game Telemetry Actions in Star Citizen’s telemetry options.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.text_edit_singleline(&mut self.action_search);
        });
        ui.small("Click an action ID to copy its serial command.");
        let query = self.action_search.trim().to_ascii_lowercase();
        let filtered: Vec<_> = actions
            .iter()
            .filter(|action| {
                action.action_name.to_ascii_lowercase().contains(&query)
                    || action.category.to_ascii_lowercase().contains(&query)
            })
            .collect();
        if filtered.is_empty() {
            ui.label("No matching actions.");
        }
        egui::ScrollArea::vertical().show_rows(ui, 20., filtered.len(), |ui, range| {
            for action in &filtered[range] {
                ui.horizontal(|ui| {
                    if ui.link(&action.action_name).clicked() {
                        ui.ctx().copy_text(format!("ACTION {}", action.action_name));
                    }
                    ui.weak(&action.category);
                    if action.holdable {
                        ui.weak("Hold supported");
                    }
                });
            }
        });
    }
    fn source_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Telemetry source");
        let busy = self.devices.iter().any(DevicePanel::busy);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.source, Source::Simulated, "Simulator");
                ui.selectable_value(&mut self.source, Source::Live, "Live game");
            });
            if self.source == Source::Live {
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
            ui.small("Disconnect all serial devices to change the telemetry source.");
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
    fn select_device(&mut self, ui: &mut egui::Ui) {
        if let Some(device) = self.devices.get(self.selected) {
            egui::ComboBox::from_id_salt("selected device")
                .selected_text(device.label(self.selected))
                .show_ui(ui, |ui| {
                    for (index, panel) in self.devices.iter().enumerate() {
                        ui.selectable_value(&mut self.selected, index, panel.label(index));
                    }
                });
        }
    }
    fn serial_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Serial devices");
        self.select_device(ui);
        ui.horizontal(|ui| {
            if ui.button("Add device").clicked() {
                let config = Device {
                    name: format!("Device {}", self.next_id),
                    ..Device::default()
                };
                self.devices.push(DevicePanel::new(self.next_id, config));
                self.next_id += 1;
                self.selected = self.devices.len() - 1;
            }
            if ui
                .add_enabled(
                    self.devices.get(self.selected).is_some_and(|p| !p.busy()),
                    egui::Button::new("Remove device"),
                )
                .clicked()
            {
                self.devices.remove(self.selected);
                self.selected = self.selected.min(self.devices.len().saturating_sub(1));
            }
        });
        let Some(panel) = self.devices.get_mut(self.selected) else {
            return;
        };
        ui.separator();
        let action = ui
            .push_id(panel.id, |ui| {
                panel.show(ui, &self.frames, &self.ports, self.scan.is_some())
            })
            .inner;
        match action {
            DeviceAction::Scan => self.scan_ports(),
            DeviceAction::Connect => {
                if let Err(message) = connect_device(
                    &mut self.devices,
                    self.selected,
                    &self.frames,
                    self.actions.as_ref(),
                ) {
                    self.notice = message;
                } else {
                    self.notice.clear();
                }
            }
            DeviceAction::None => {}
        }
    }
    fn diagnostics(&mut self, ui: &mut egui::Ui) {
        ui.heading("Diagnostics");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.device_diagnostics, true, "Device traffic");
            ui.selectable_value(&mut self.device_diagnostics, false, "Application events");
        });
        let entries = if self.device_diagnostics {
            self.select_device(ui);
            let Some(panel) = self.devices.get(self.selected) else {
                ui.label("No devices configured");
                return;
            };
            ui.checkbox(&mut self.rx_only, "Received only");
            if self.rx_only {
                panel.monitor.received()
            } else {
                panel.monitor.recent()
            }
        } else {
            self.monitor.recent()
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in entries {
                ui.monospace(entry);
            }
        });
    }
    fn save(&mut self) {
        let result = (|| {
            let address = self
                .address
                .parse()
                .map_err(|_| "Invalid game address".to_owned())?;
            let path = self
                .path
                .as_ref()
                .ok_or("Configuration directory unavailable")?;
            let config = Config {
                address,
                source: self.source,
                devices: self.devices.iter().map(|p| p.config.clone()).collect(),
                ..Config::default()
            };
            config.save(path).map_err(|e| e.to_string())?;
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
                    (Tab::Actions, "Actions"),
                    (Tab::Serial, "Serial devices"),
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
            Tab::Actions => self.actions_panel(ui),
            Tab::Serial => {
                egui::ScrollArea::vertical().show(ui, |ui| self.serial_panel(ui));
            }
            Tab::Diagnostics => self.diagnostics(ui),
        });
        if !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let workers: Vec<_> = self
            .devices
            .iter_mut()
            .filter_map(|p| p.worker.take())
            .collect();
        tokio::runtime::Handle::current().block_on(async {
            let mut closing = tokio::task::JoinSet::new();
            for worker in workers {
                closing.spawn(worker.close());
            }
            while closing.join_next().await.is_some() {}
        });
        if let Some(t) = self.source_task.take() {
            t.abort();
        }
    }
}

fn connect_device(
    devices: &mut [DevicePanel],
    selected: usize,
    frames: &Receiver,
    actions: Option<&GameActions>,
) -> Result<(), String> {
    let port = &devices[selected].config.port;
    if devices[selected].busy() {
        return Err("This device is already active".into());
    }
    if port != MOCK_PORT
        && let Some(owner) = devices
            .iter()
            .find(|p| p.busy() && same_port(&p.config.port, port))
    {
        return Err(format!("{port} is in use by {}.", owner.config.name));
    }
    devices[selected].connect(frames.clone(), actions.cloned())
}

#[cfg(windows)]
fn same_port(left: &str, right: &str) -> bool {
    let normalize = |s: &str| s.trim().trim_start_matches(r"\\.\").to_ascii_uppercase();
    normalize(left) == normalize(right)
}

#[cfg(not(windows))]
fn same_port(left: &str, right: &str) -> bool {
    left == right
        || matches!((std::fs::canonicalize(left),std::fs::canonicalize(right)), (Ok(a),Ok(b)) if a==b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn retrying_device_reserves_only_its_own_port() {
        let (_source, frames) = store();
        let missing = Device {
            port: "missing/scta-device".into(),
            ..Device::default()
        };
        let mut devices = vec![
            DevicePanel::new(1, missing.clone()),
            DevicePanel::new(2, missing),
            DevicePanel::new(3, Device::default()),
        ];
        connect_device(&mut devices, 0, &frames, None).unwrap();
        let mut stats = devices[0].worker.as_ref().unwrap().stats.clone();
        tokio::time::timeout(
            Duration::from_secs(5),
            stats.wait_for(|s| s.retry_in.is_some()),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            connect_device(&mut devices, 1, &frames, None)
                .unwrap_err()
                .contains("in use")
        );
        connect_device(&mut devices, 2, &frames, None).unwrap();
        devices[0].worker.take().unwrap().close().await;
        assert!(devices[2].busy());
        connect_device(&mut devices, 1, &frames, None).unwrap();
        for d in &mut devices {
            if let Some(w) = d.worker.take() {
                w.close().await;
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn recognizes_windows_com_aliases() {
        assert!(same_port("COM7", r"\\.\com7"));
        assert!(!same_port("COM7", "COM17"));
    }
}
