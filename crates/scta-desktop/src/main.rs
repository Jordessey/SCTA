#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod credentials;
mod device;
#[cfg(windows)]
mod installation;
mod settings;
mod theme;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update_panel;
#[cfg(any(windows, test))]
mod updates;
use device::{DeviceAction, DevicePanel};
use eframe::egui::{self, RichText};
use scta_core::{
    Monitor, Receiver, Snapshot, State,
    config::{Config, Device, MOCK_PORT, Source},
    registry::Registry,
    store,
};
use scta_telemetry::GameActions;
use settings::{SaveRequest, SavedSettings};

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};
use tokio::{runtime::Builder, sync::oneshot, task::JoinHandle};

fn main() -> eframe::Result {
    #[cfg(windows)]
    let _installation_guard = {
        use eframe::Error::AppCreation;
        if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--remove-user-data"))
        {
            return Config::path()
                .and_then(|path| credentials::remove_saved_data(&path))
                .map_err(|error| AppCreation(error.into()));
        }
        match installation::claim_instance().map_err(|error| AppCreation(Box::new(error)))? {
            Some(marker) => marker,
            None => return Ok(()),
        }
    };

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
            let app = App::new();
            #[cfg(windows)]
            if let Err(error) = tray::install(cc) {
                app.monitor.push(error.to_string());
            }
            Ok(Box::new(app))
        }),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Telemetry,
    Actions,
    Serial,
    Diagnostics,
    #[cfg(windows)]
    Updates,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Telemetry => "Telemetry",
            Self::Actions => "Game actions",
            Self::Serial => "Serial devices",
            Self::Diagnostics => "Diagnostics",
            #[cfg(windows)]
            Self::Updates => "Updates",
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
    show_passphrase: bool,
    passphrase_changed: bool,
    credential_load: Option<oneshot::Receiver<Result<Option<String>, String>>>,
    saved_settings: Option<SavedSettings>,
    pending_devices: BTreeMap<usize, Option<Device>>,
    saving: Option<SaveRequest>,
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
    registry: Registry,
    show_registry: bool,
    action_search: String,
    notice: String,
    #[cfg(windows)]
    updates: update_panel::UpdatePanel,
}

impl App {
    fn new() -> Self {
        let monitor = Monitor::default();
        let path = Config::path().map_err(|e| monitor.push(e.to_string())).ok();
        Self::load(path, monitor)
    }

    fn load(path: Option<PathBuf>, monitor: Monitor) -> Self {
        let mut notice = String::new();
        let (config, saved_settings) = match path.as_deref().map(Config::load).transpose() {
            Ok(Some(config)) => {
                let ids = (1..=config.devices.len()).collect();
                (config.clone(), Some(SavedSettings::new(config, ids)))
            }
            Ok(None) => (Config::default(), None),
            Err(error) => {
                notice = format!(
                    "Could not read settings: {error}. Save settings explicitly to replace the file."
                );
                monitor.push(&notice);
                (Config::default(), None)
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
        let schema = scta_telemetry::schema_key();
        let registry = Registry::open(path.as_deref(), &schema).unwrap_or_else(|error| {
            monitor.push(format!(
                "Could not load the telemetry field registry: {error:#}"
            ));
            Registry::open(None, &schema).expect("in-memory registry")
        });
        let mut app = Self {
            address: config.address.to_string(),
            source: config.source,
            path,
            secret: String::new(),
            remember_passphrase: config.remember_passphrase,
            remembered: config.remember_passphrase,
            show_passphrase: false,
            passphrase_changed: false,
            credential_load,
            saved_settings,
            pending_devices: BTreeMap::new(),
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
            registry,
            show_registry: false,
            action_search: String::new(),
            notice,
            #[cfg(windows)]
            updates: update_panel::UpdatePanel::new(),
        };
        app.scan_ports();
        if app.active_source == Source::Simulated || app.credential_load.is_none() {
            app.restore_serial_devices();
        }
        app
    }

    fn restore_serial_devices(&mut self) {
        for index in 0..self.devices.len() {
            if self.devices[index].config.connect_on_startup
                && let Err(error) = connect_device(
                    &mut self.devices,
                    index,
                    &self.frames,
                    self.actions.as_ref(),
                )
            {
                let panel = &self.devices[index];
                let message = format!("Could not restore {}: {error}", panel.config.name);
                panel.monitor.push(&message);
                self.monitor.push(message);
            }
        }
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
                    self.registry.clone(),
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
                                .add(
                                    theme::field(&mut self.secret, input_width)
                                        .password(!self.show_passphrase),
                                )
                                .changed();
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut self.show_passphrase, "Show passphrase");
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
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.show_registry, false, "Live properties");
            ui.selectable_value(&mut self.show_registry, true, "Observed fields");
            if self.show_registry {
                ui.weak(scta_telemetry::API_PACKAGE);
            }
        });
        if self.show_registry {
            ui.add(theme::field(&mut self.search, 270.).hint_text("Filter property paths"));
            let paths = self.registry.paths();
            let rows: Vec<_> = paths
                .iter()
                .filter(|(path, _)| path.contains(self.search.trim()))
                .collect();
            if rows.is_empty() {
                ui.label(if paths.is_empty() {
                    "Connect to the live game to discover fields."
                } else {
                    "No matching properties."
                });
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.;
            theme::table_header(ui, ["Property path", "Type", ""]);
            theme::list_scroll().id_salt("observed fields").show_rows(
                ui,
                theme::ROW_HEIGHT,
                rows.len(),
                |ui, range| {
                    for index in range {
                        let (path, kind) = rows[index];
                        theme::table_row(
                            ui,
                            Some(index),
                            [
                                RichText::new(path.as_str())
                                    .monospace()
                                    .color(theme::ACCENT),
                                RichText::new(kind.as_str()).color(theme::MUTED),
                                RichText::new(""),
                            ],
                            Some(path.clone()),
                        );
                    }
                },
            );
            return;
        }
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
        if self.active_source == Source::Live && self.credential_load.is_some() {
            theme::card(ui, |ui| {
                ui.label("Loading the saved game connection before restoring serial devices.")
            });
            return;
        }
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
                let removed = self.devices.remove(self.selected);
                self.remember_device(removed.id, None);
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
                    self.set_startup_connection(true);
                }
            }
            DeviceAction::Disconnect => {
                self.disconnect_selected_device();
            }
            DeviceAction::None => {}
        }
    }

    fn disconnect_selected_device(&mut self) {
        if let Some(worker) = self.devices[self.selected].worker.as_mut() {
            worker.request_stop();
        }
        self.set_startup_connection(false);
    }

    fn set_startup_connection(&mut self, enabled: bool) {
        let panel = &mut self.devices[self.selected];
        panel.config.connect_on_startup = enabled;
        let id = panel.id;
        let mut config = if enabled {
            panel.config.clone()
        } else {
            self.pending_devices
                .get(&id)
                .and_then(Option::as_ref)
                .or_else(|| self.saved_settings.as_ref()?.device(id))
                .unwrap_or(&panel.config)
                .clone()
        };
        config.connect_on_startup = enabled;
        self.remember_device(id, Some(config));
    }

    fn remember_device(&mut self, id: usize, device: Option<Device>) {
        if self.saved_settings.is_some() {
            self.pending_devices.insert(id, device);
            self.save_device_changes();
        } else if self.path.is_some() {
            self.notice = "Save settings to remember serial connections.".into();
        }
    }
    fn diagnostics(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.device_diagnostics, true, "Device traffic");
            ui.selectable_value(&mut self.device_diagnostics, false, "Application events");
            if ui.button("Clear all logs").clicked() {
                self.monitor.clear();
                for device in &self.devices {
                    device.monitor.clear();
                }
            }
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
                            ui.add(
                                egui::Label::new(RichText::new(entry).monospace())
                                    .wrap()
                                    .selectable(true),
                            );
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
        let ids = self.devices.iter().map(|panel| panel.id).collect();
        self.pending_devices.clear();
        self.saving = Some(SaveRequest::start(
            path,
            SavedSettings::new(config, ids),
            change,
            true,
        ));
        self.notice.clear();
    }

    fn save_device_changes(&mut self) {
        if self.saving.is_some() || self.pending_devices.is_empty() {
            return;
        }
        if let (Some(path), Some(saved)) = (&self.path, &mut self.saved_settings) {
            saved.update_devices(std::mem::take(&mut self.pending_devices));
            self.saving = Some(SaveRequest::start(
                path.clone(),
                saved.clone(),
                credentials::Change::Keep,
                false,
            ));
        }
    }

    fn finish_save(&mut self, result: Result<SavedSettings, String>, explicit: bool) {
        match result {
            Ok(saved) => {
                self.remembered = saved.config.remember_passphrase;
                self.saved_settings = Some(saved);
                if explicit {
                    self.passphrase_changed = false;
                    if let Some(path) = &self.path {
                        self.notice = format!("Saved {}", path.display());
                    }
                }
            }
            Err(error) => {
                self.notice = format!("Could not save settings: {error}");
                self.monitor.push(&self.notice);
            }
        }
    }

    fn poll_settings(&mut self) {
        if let Some(load) = &mut self.credential_load {
            match load.try_recv() {
                Ok(Ok(Some(secret))) => {
                    self.secret = secret;
                    if self.source == Source::Live {
                        self.apply_source();
                    }
                }
                Ok(Ok(None)) => self.notice = "No saved passphrase for this game address.".into(),
                Ok(Err(error)) => self.notice = error,
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.notice = "Could not load the saved passphrase.".into();
                }
                Err(oneshot::error::TryRecvError::Empty) => return,
            }
            self.credential_load = None;
            if self.active_source == Source::Live {
                self.restore_serial_devices();
            }
        }
        if let Some(save) = &mut self.saving {
            let result = match save.result.try_recv() {
                Ok(result) => result,
                Err(oneshot::error::TryRecvError::Closed) => Err("Settings write ended.".into()),
                Err(oneshot::error::TryRecvError::Empty) => return,
            };
            let explicit = save.explicit;
            self.saving = None;
            self.finish_save(result, explicit);
        }
        self.save_device_changes();
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let width = if ui.ctx().content_rect().width() < 730. {
            142.
        } else {
            188.
        };
        egui::Panel::left("navigation")
            .resizable(false)
            .exact_size(width)
            .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(14))
            .show_separator_line(true)
            .show(ui, |ui| {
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
                    #[cfg(windows)]
                    (Tab::Updates, "Updates"),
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

    fn status_bar(&self, ui: &mut egui::Ui) {
        let frame = self.frames.borrow().clone();
        egui::Panel::top("connection status")
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(18, 9)),
            )
            .show(ui, |ui| {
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
                });
                if !self.notice.is_empty() {
                    ui.separator();
                    ui.label(&self.notice);
                }
            });
    }
}
impl eframe::App for App {
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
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
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.sidebar(ui);
        self.status_bar(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BACKGROUND).inner_margin(18))
            .show(ui, |ui| {
                ui.heading(self.tab.title());
                ui.add_space(6.);
                match self.tab {
                    Tab::Telemetry => self.source_panel(ui),
                    Tab::Actions => self.actions_panel(ui),
                    Tab::Serial => {
                        theme::list_scroll().show(ui, |ui| self.serial_panel(ui));
                    }
                    Tab::Diagnostics => self.diagnostics(ui),
                    #[cfg(windows)]
                    Tab::Updates => self.updates.show(ui),
                }
            });
        if !ui.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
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
        if let Err(error) = self.registry.save() {
            self.monitor.push(format!(
                "Could not save telemetry field registry: {error:#}"
            ));
        }
        let runtime = tokio::runtime::Handle::current();
        self.save_device_changes();
        while let Some(save) = self.saving.take() {
            let result = runtime
                .block_on(save.result)
                .unwrap_or_else(|_| Err("Settings write ended.".into()));
            self.finish_save(result, save.explicit);
            self.save_device_changes();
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
    async fn renders_each_tab_at_narrow_and_wide_window_sizes() {
        let mut app = App::load(None, Monitor::default());
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        for width in [540., 1080.] {
            for tab in [
                Tab::Telemetry,
                Tab::Actions,
                Tab::Serial,
                Tab::Diagnostics,
                #[cfg(windows)]
                Tab::Updates,
            ] {
                app.tab = tab;
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 740.),
                        )),
                        ..Default::default()
                    },
                    |ui| eframe::App::ui(&mut app, ui, &mut frame),
                );
                assert!(!output.shapes.is_empty());
                output.drop_without_applying_deltas();
            }
        }
        app.source_task.take().unwrap().abort();
    }

    #[tokio::test]
    async fn hidden_window_logic_processes_background_results() {
        let mut app = App::load(None, Monitor::default());
        let (scan_tx, scan_rx) = oneshot::channel();
        scan_tx.send(Ok(vec!["test-port".into()])).unwrap();
        app.scan = Some(scan_rx);
        let (credential_tx, credential_rx) = oneshot::channel();
        credential_tx.send(Ok(None)).unwrap();
        app.credential_load = Some(credential_rx);

        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .minimized = Some(true);
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.run_logic(&input, |ctx| {
            assert!(ctx.input(|input| input.viewport().minimized.unwrap_or(false)));
            eframe::App::logic(&mut app, ctx, &mut frame);
        });

        assert_eq!(app.ports, ["test-port"]);
        assert!(app.scan.is_none());
        assert!(app.credential_load.is_none());
        assert_eq!(app.notice, "No saved passphrase for this game address.");
        app.source_task.take().unwrap().abort();
    }

    #[tokio::test]
    async fn restores_only_requested_devices_and_remembers_explicit_disconnect() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let config = Config {
            devices: vec![
                Device {
                    connect_on_startup: true,
                    ..Device::default()
                },
                Device::default(),
            ],
            ..Config::default()
        };
        config.save(&path).unwrap();
        let mut app = App::load(Some(path.clone()), Monitor::default());
        let worker = app.devices[0].worker.as_ref().unwrap();
        let mut stats = worker.stats.clone();
        tokio::time::timeout(Duration::from_secs(3), stats.wait_for(|s| s.messages > 0))
            .await
            .unwrap()
            .unwrap();
        assert!(app.devices[1].worker.is_none());
        app.devices[0].worker.take().unwrap().close().await;
        assert!(Config::load(&path).unwrap().devices[0].connect_on_startup);

        let mut app = App::load(Some(path.clone()), Monitor::default());
        app.disconnect_selected_device();
        app.save_device_changes();
        let saved = app.saving.take().unwrap().result.await.unwrap().unwrap();
        app.finish_save(Ok(saved), false);
        app.devices[0].worker.take().unwrap().close().await;
        let app = App::load(Some(path), Monitor::default());
        assert!(app.devices.iter().all(|panel| panel.worker.is_none()));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn saved_passphrase_starts_live_telemetry_and_restores_serial() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let game = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut config = Config {
            source: Source::Live,
            address: game.local_addr().unwrap(),
            remember_passphrase: true,
            devices: vec![Device {
                connect_on_startup: true,
                ..Device::default()
            }],
            ..Config::default()
        };
        credentials::save(
            &path,
            &config,
            credentials::Change::Store("test-passphrase".into()),
        )
        .unwrap();
        let mut app = App::load(Some(path.clone()), Monitor::default());
        tokio::time::timeout(Duration::from_secs(3), async {
            while app.credential_load.is_some() {
                app.poll_settings();
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            game.accept().await.unwrap();
        })
        .await
        .unwrap();
        assert!(app.actions.is_some());
        app.devices[0].worker.take().unwrap().close().await;
        app.source_task.take().unwrap().abort();
        config.remember_passphrase = false;
        credentials::save(&path, &config, credentials::Change::Forget).unwrap();
    }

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
