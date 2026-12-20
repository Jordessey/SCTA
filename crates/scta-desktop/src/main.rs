#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod credentials;
mod device;
mod theme;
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
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/scta.png"))
        .map_err(|error| eframe::Error::AppCreation(Box::new(error)))?;
    eframe::run_native(
        "Star Citizen Telemetry Agent",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1080., 740.])
                .with_min_inner_size([540., 450.])
                .with_icon(icon),
            ..Default::default()
        },
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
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

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Telemetry => "Telemetry",
            Self::Actions => "Game actions",
            Self::Serial => "Serial devices",
            Self::Diagnostics => "Diagnostics",
        }
    }
}

struct App {
    source: Source,
    path: Option<PathBuf>,
    address: String,
    secret: String,
    remember_passphrase: bool,
    remembered: bool,
    passphrase_changed: bool,
    credential_load: Option<oneshot::Receiver<Result<Option<String>, String>>>,
    saving: Option<oneshot::Receiver<Result<(bool, String), String>>>,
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
        let credential_load = path
            .as_ref()
            .filter(|_| config.remember_passphrase)
            .map(|path| {
                let path = path.clone();
                let address = config.address;
                let (tx, rx) = oneshot::channel();
                tokio::task::spawn_blocking(move || {
                    let _ =
                        tx.send(credentials::load(&path, address).map_err(|e| format!("{e:#}")));
                });
                rx
            });
        let active_source = config.source;
        let task = match active_source {
            Source::Simulated => Some(tokio::spawn(scta_telemetry::simulate(tx))),
            Source::Live => {
                tx.send_replace(
                    Snapshot::status(State::Disconnected(
                        "Apply the live source to connect".into(),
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
            remember_passphrase: config.remember_passphrase,
            remembered: config.remember_passphrase,
            passphrase_changed: false,
            credential_load,
            saving: None,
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
        let Some(game) = &self.actions else {
            theme::card(ui, |ui| {
                ui.label("Connect to the live game to see available actions.")
            });
            return;
        };
        let actions = match game.catalog() {
            Ok(actions) => actions,
            Err(reason) => {
                theme::card(ui, |ui| {
                    ui.label(reason.as_ref());
                    ui.weak("Enable Game Telemetry Actions in Star Citizen’s telemetry options.");
                });
                return;
            }
        };
        if actions.is_empty() {
            theme::card(ui, |ui| {
                ui.label("The game reported no triggerable actions.");
                ui.weak("Enable Game Telemetry Actions in Star Citizen’s telemetry options.");
            });
            return;
        }
        let (changed, filtered) = ui
            .horizontal(|ui| {
                let width = (ui.available_width() - 92.).clamp(135., 340.);
                let filter = ui.add(
                    theme::field(&mut self.action_search, width)
                        .hint_text("Filter by action ID or category"),
                );
                let query = self.action_search.trim().to_ascii_lowercase();
                let filtered: Vec<_> = actions
                    .iter()
                    .filter(|action| {
                        action.action_name.to_ascii_lowercase().contains(&query)
                            || action.category.to_ascii_lowercase().contains(&query)
                    })
                    .collect();
                ui.weak(format!("{} actions", filtered.len()));
                (filter.changed(), filtered)
            })
            .inner;
        ui.weak("Click an action ID to copy its serial command.");
        ui.add_space(5.);
        if filtered.is_empty() {
            theme::card(ui, |ui| ui.label("No matching actions."));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.;
        theme::table_header(ui, ["Action ID", "Category", "Input"]);
        let mut scroll = theme::list_scroll().id_salt("actions list");
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, theme::ROW_HEIGHT, filtered.len(), |ui, range| {
            for index in range {
                let action = filtered[index];
                theme::table_row(
                    ui,
                    Some(index),
                    [
                        RichText::new(&action.action_name)
                            .monospace()
                            .color(theme::ACCENT),
                        RichText::new(&action.category).color(theme::MUTED),
                        RichText::new(if action.holdable { "Tap / hold" } else { "Tap" }),
                    ],
                    Some(format!("ACTION {}", action.action_name)),
                );
            }
        });
    }
    fn source_panel(&mut self, ui: &mut egui::Ui) {
        let busy = self.devices.iter().any(DevicePanel::busy);
        let loading = self.credential_load.is_some();
        theme::card(ui, |ui| {
            theme::section(ui, "Telemetry source");
            ui.add_enabled_ui(!busy && !loading && self.saving.is_none(), |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.source, Source::Simulated, "Simulator");
                    ui.selectable_value(&mut self.source, Source::Live, "Live game");
                });
                if self.source == Source::Live {
                    let input_width = (ui.available_width() - 135.).clamp(110., 280.);
                    egui::Grid::new("endpoint")
                        .spacing([12., 7.])
                        .show(ui, |ui| {
                            ui.label("Game address");
                            if ui
                                .add(theme::field(&mut self.address, input_width))
                                .changed()
                            {
                                self.secret.clear();
                                self.passphrase_changed = true;
                            }
                            ui.end_row();
                            ui.label("Game passphrase");
                            self.passphrase_changed |= ui
                                .add(theme::field(&mut self.secret, input_width).password(true))
                                .changed();
                            ui.end_row();
                        });
                    ui.checkbox(&mut self.remember_passphrase, "Remember passphrase")
                        .on_hover_text("Save settings to store it in your OS credential store.");
                }
                if ui.add(theme::primary("Apply source")).clicked() {
                    self.apply_source();
                }
            });
            if busy {
                ui.weak("Disconnect all serial devices to change the telemetry source.");
            }
            if loading {
                ui.weak("Loading passphrase from the OS credential store…");
            }
        });
        ui.add_space(10.);
        theme::section(ui, "Properties");
        let frame = self.frames.borrow().clone();
        let (changed, filtered) = ui
            .horizontal(|ui| {
                let width = (ui.available_width() - 92.).clamp(135., 340.);
                let filter = ui
                    .add(theme::field(&mut self.search, width).hint_text("Filter property paths"));
                let filtered: Vec<_> = frame
                    .fields
                    .iter()
                    .filter(|(key, _)| key.contains(self.search.trim()))
                    .collect();
                ui.weak(format!("{} fields", filtered.len()));
                (filter.changed(), filtered)
            })
            .inner;
        if filtered.is_empty() {
            theme::card(ui, |ui| {
                ui.label(if frame.fields.is_empty() {
                    "Waiting for telemetry."
                } else {
                    "No matching properties."
                })
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.;
        theme::table_header(ui, ["Property path", "Type", "Value"]);
        let mut scroll = theme::list_scroll().id_salt("properties list");
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, theme::ROW_HEIGHT, filtered.len(), |ui, range| {
            for index in range {
                let (key, prop) = filtered[index];
                theme::table_row(
                    ui,
                    Some(index),
                    [
                        RichText::new(key.as_str()).monospace().color(theme::ACCENT),
                        RichText::new(prop.kind).color(theme::MUTED),
                        RichText::new(prop.value.to_string()).monospace(),
                    ],
                    Some(key.to_string()),
                );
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
        ui.horizontal_wrapped(|ui| {
            self.select_device(ui);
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
        ui.add_space(7.);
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
        if entries.is_empty() {
            theme::card(ui, |ui| ui.label("No events to show."));
            return;
        }
        theme::card(ui, |ui| {
            theme::list_scroll().show(ui, |ui| {
                for (index, entry) in entries.iter().enumerate() {
                    let fill = if index.is_multiple_of(2) {
                        theme::FIELD
                    } else {
                        theme::SURFACE
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .corner_radius(5)
                        .inner_margin(9)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(entry).monospace()).wrap());
                        });
                }
            });
        });
    }
    fn save(&mut self) {
        let Ok(address) = self.address.parse() else {
            self.notice = "Invalid game address.".into();
            return;
        };
        let Some(path) = self.path.clone() else {
            self.notice = "Configuration directory unavailable.".into();
            return;
        };
        let config = Config {
            address,
            source: self.source,
            remember_passphrase: self.remember_passphrase,
            devices: self.devices.iter().map(|p| p.config.clone()).collect(),
            ..Config::default()
        };
        let change = if self.remember_passphrase && (!self.remembered || self.passphrase_changed) {
            credentials::Change::Store(self.secret.clone())
        } else if !self.remember_passphrase && self.remembered {
            credentials::Change::Forget
        } else {
            credentials::Change::Keep
        };
        let (tx, rx) = oneshot::channel();
        self.saving = Some(rx);
        self.notice.clear();
        tokio::task::spawn_blocking(move || {
            let result = credentials::save(&path, &config, change)
                .map(|()| {
                    (
                        config.remember_passphrase,
                        format!("Saved {}", path.display()),
                    )
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
    }

    fn poll_settings(&mut self) {
        if let Some(load) = &mut self.credential_load {
            match load.try_recv() {
                Ok(Ok(Some(secret))) => self.secret = secret,
                Ok(Ok(None)) => self.notice = "No saved passphrase for this game address.".into(),
                Ok(Err(error)) => self.notice = error,
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.notice = "Could not load the saved passphrase.".into();
                }
                Err(oneshot::error::TryRecvError::Empty) => return,
            }
            self.credential_load = None;
        }
        if let Some(save) = &mut self.saving {
            match save.try_recv() {
                Ok(Ok((remembered, notice))) => {
                    self.remembered = remembered;
                    self.passphrase_changed = false;
                    self.notice = notice;
                }
                Ok(Err(error)) => self.notice = error,
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.notice = "Could not save settings.".into();
                }
                Err(oneshot::error::TryRecvError::Empty) => return,
            }
            self.saving = None;
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let width = if ctx.content_rect().width() < 730. {
            142.
        } else {
            188.
        };
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(width)
            .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(14))
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.add_space(4.);
                ui.label(
                    RichText::new("SCTA")
                        .size(28.)
                        .strong()
                        .color(theme::ACCENT),
                );
                ui.label(
                    RichText::new("Star Citizen Telemetry")
                        .size(12.)
                        .color(theme::MUTED),
                );
                ui.add_space(17.);
                for (tab, title) in [
                    (Tab::Telemetry, "Telemetry"),
                    (Tab::Actions, "Actions"),
                    (Tab::Serial, "Serial devices"),
                    (Tab::Diagnostics, "Diagnostics"),
                ] {
                    let selected = self.tab == tab;
                    let button = egui::Button::new(RichText::new(title).color(if selected {
                        theme::ACCENT
                    } else {
                        theme::TEXT
                    }))
                    .selected(selected)
                    .frame_when_inactive(selected)
                    .min_size(egui::vec2(ui.available_width(), 38.));
                    if ui.add(button).clicked() {
                        self.tab = tab;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    let label = if self.saving.is_some() {
                        "Saving…"
                    } else {
                        "Save settings"
                    };
                    if ui
                        .add_enabled(
                            self.saving.is_none() && self.credential_load.is_none(),
                            theme::primary(label).min_size(egui::vec2(ui.available_width(), 36.)),
                        )
                        .clicked()
                    {
                        self.save();
                    }
                });
            });
    }

    fn status_bar(&self, ctx: &egui::Context) {
        let frame = self.frames.borrow().clone();
        egui::TopBottomPanel::top("connection status")
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(18, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    egui::Frame::new()
                        .fill(theme::ACCENT_SURFACE)
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(match self.active_source {
                                    Source::Simulated => "Simulator",
                                    Source::Live => "Live game",
                                })
                                .strong()
                                .color(theme::ACCENT),
                            );
                        });
                    let (status, color) = match &frame.state {
                        State::Connecting => ("Connecting", theme::ACCENT),
                        State::Disconnected(_) => ("Disconnected", theme::MUTED),
                        State::Streaming if frame.fresh() => ("Receiving", theme::SUCCESS),
                        State::Streaming => ("Stale", theme::ACCENT),
                    };
                    ui.label(RichText::new(status).color(color));
                    if let State::Disconnected(reason) = &frame.state {
                        ui.weak(reason);
                    }
                    if let Some(hz) = frame.hz {
                        ui.weak(format!("{hz:.1} Hz input"));
                    }
                    if let Some(at) = frame.received {
                        ui.weak(format!("{} ms since update", at.elapsed().as_millis()));
                    }
                });
                if !self.notice.is_empty() {
                    ui.separator();
                    ui.label(&self.notice);
                }
            });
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
        self.poll_settings();
        self.sidebar(ctx);
        self.status_bar(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BACKGROUND).inner_margin(18))
            .show(ctx, |ui| {
                ui.heading(self.tab.title());
                ui.add_space(6.);
                match self.tab {
                    Tab::Telemetry => self.source_panel(ui),
                    Tab::Actions => self.actions_panel(ui),
                    Tab::Serial => {
                        theme::list_scroll().show(ui, |ui| self.serial_panel(ui));
                    }
                    Tab::Diagnostics => self.diagnostics(ui),
                }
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
