use crate::theme;
use eframe::egui::{self, RichText};
use scta_core::{
    Monitor, Receiver,
    config::{Device, MOCK_PORT},
};
use scta_expressions::Template;
use scta_serial::{Recorder, Worker};
use scta_telemetry::GameActions;

pub enum DeviceAction {
    None,
    Scan,
    Connect,
    Disconnect,
}

pub struct DevicePanel {
    pub id: usize,
    pub config: Device,
    pub monitor: Monitor,
    pub worker: Option<Worker>,
    compiled: Result<Template, String>,
}

impl DevicePanel {
    pub fn new(id: usize, config: Device) -> Self {
        let compiled = Template::parse(&config.template).map_err(|e| e.to_string());
        Self {
            id,
            config,
            compiled,
            worker: None,
            monitor: Monitor::default(),
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.finished())
    }

    pub fn label(&self, index: usize) -> String {
        let status = match &self.worker {
            Some(w) if !w.finished() && w.stats.borrow().connected => "connected",
            Some(w) if !w.finished() && w.stats.borrow().retry_in.is_some() => "retrying",
            Some(w) if !w.finished() => "connecting",
            _ => "disconnected",
        };
        format!(
            "{} · {} · {} · {}",
            index + 1,
            self.config.name,
            self.config.port,
            status
        )
    }

    pub fn connect(
        &mut self,
        frames: Receiver,
        actions: Option<GameActions>,
    ) -> Result<(), String> {
        self.worker = Some(
            Worker::connect_with_actions(
                self.config.clone(),
                frames,
                self.monitor.clone(),
                Recorder::default(),
                actions,
            )
            .map_err(|e| format!("{e:#}"))?,
        );
        Ok(())
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        frames: &Receiver,
        ports: &[String],
        scanning: bool,
    ) -> DeviceAction {
        let mut action = DeviceAction::None;
        let busy = self.busy();
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                theme::section(ui, "Connection");
                if busy {
                    if ui.button("Disconnect serial").clicked() {
                        action = DeviceAction::Disconnect;
                    }
                } else if ui
                    .add_enabled(self.compiled.is_ok(), theme::primary("Connect serial"))
                    .clicked()
                {
                    action = DeviceAction::Connect;
                }
                if !busy
                    && self.config.connect_on_startup
                    && ui.button("Keep disconnected at startup").clicked()
                {
                    action = DeviceAction::Disconnect;
                }
                if ui
                    .add_enabled(!scanning && !busy, egui::Button::new("Refresh ports"))
                    .clicked()
                {
                    action = DeviceAction::Scan;
                }
            });
            if self.config.connect_on_startup && busy {
                ui.weak("Connects at startup");
            }
            ui.add_enabled_ui(!busy, |ui| {
                let device = &mut self.config;
                let port_width = (ui.available_width() - 240.).clamp(75., 200.);
                egui::Grid::new("device").spacing([14., 7.]).show(ui, |ui| {
                    ui.label("Device name");
                    ui.add(theme::field(&mut device.name, 165.));
                    ui.end_row();
                    ui.label("Port");
                    ui.horizontal(|ui| {
                        ui.add(theme::field(&mut device.port, port_width));
                        egui::ComboBox::from_id_salt("ports")
                            .selected_text("Select port")
                            .width(100.)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut device.port,
                                    MOCK_PORT.to_owned(),
                                    "Mock recorder",
                                );
                                for p in ports {
                                    ui.selectable_value(&mut device.port, p.clone(), p);
                                }
                            });
                    });
                    ui.end_row();
                    ui.label("Baud rate");
                    ui.add(egui::DragValue::new(&mut device.baud_rate).range(1..=u32::MAX));
                    ui.end_row();
                    ui.label("After opening, wait");
                    ui.add(
                        egui::DragValue::new(&mut device.open_delay_ms)
                            .range(0..=30000)
                            .suffix(" ms"),
                    )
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
                ui.checkbox(
                    &mut device.auto_reconnect,
                    "Automatically reconnect to this port",
                );
                ui.add_enabled(
                    device.port != MOCK_PORT,
                    egui::Checkbox::new(
                        &mut device.accept_game_actions,
                        "Accept game action commands",
                    ),
                )
                .on_hover_text("Allow this device to send ACTION commands to the live game.");
            });
            if let Some(worker) = &self.worker {
                let stats = worker.stats.borrow();
                let (status, color) = if let Some(delay) = stats.retry_in {
                    (
                        format!("Waiting to reconnect ({} s interval)", delay.as_secs()),
                        theme::ACCENT,
                    )
                } else if stats.connected {
                    ("Connected".into(), theme::SUCCESS)
                } else if worker.finished() {
                    ("Disconnected".into(), theme::MUTED)
                } else {
                    ("Opening".into(), theme::ACCENT)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(status).color(color));
                    ui.weak(format!(
                        "{} TX messages · {} TX bytes · {} RX bytes",
                        stats.messages, stats.bytes, stats.received_bytes
                    ));
                });
                if !self.config.after_open.is_empty() {
                    ui.weak(format!(
                        "Opening messages written: {}",
                        stats.opening_messages
                    ));
                }
                if let Some(error) = &stats.error {
                    ui.colored_label(theme::ERROR, error);
                }
            }
        });
        theme::card(ui, |ui| {
            theme::section(ui, "Message template");
            ui.add_enabled_ui(!busy, |ui| {
                let template = &mut self.config.template;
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
                ui.checkbox(&mut self.config.log_tx, "Log outgoing serial messages");
                egui::CollapsingHeader::new("Forward game events").show(ui, |ui| {
                    ui.weak("Send selected events as serial lines when live telemetry reports them.");
                    for event in scta_telemetry::game_event_names() {
                        let mut enabled = self.config.game_events.contains(event);
                        let label = match event.as_str() {
                            "GAME_EVENT_TYPE_ACTOR_SPAWN" => "Player spawned",
                            "GAME_EVENT_TYPE_ACTOR_DEAD" => "Player died",
                            "GAME_EVENT_TYPE_ACTOR_ENTER_SEAT" => "Player entered a seat",
                            "GAME_EVENT_TYPE_ACTOR_LEAVE_SEAT" => "Player left a seat",
                            "GAME_EVENT_TYPE_ACTOR_RESPAWN" => "Player respawned",
                            "GAME_EVENT_TYPE_ACTOR_DOWNED" => "Player downed",
                            other => other,
                        };
                        if ui.checkbox(&mut enabled, label).on_hover_text(event).changed() {
                            if enabled {
                                self.config.game_events.insert(event.clone());
                            } else {
                                self.config.game_events.remove(event);
                            }
                        }
                    }
                });
                let device_input_available = self.config.port != MOCK_PORT;
                egui::CollapsingHeader::new("Connection messages").show(ui, |ui| {
                    ui.label("Wait for device line");
                    ui.add_enabled(device_input_available, egui::TextEdit::singleline(&mut self.config.ready_line).hint_text("Optional, e.g. READY"))
                        .on_hover_text("Enter the exact line the board sends when ready, without its line ending. Leave blank to use only the boot delay.");
                    for (label, block) in [
                        ("After port opens", &mut self.config.after_open),
                        ("Before SCTA disconnects", &mut self.config.before_close),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::multiline(block).code_editor().desired_rows(2).desired_width(f32::INFINITY));
                    }
                    ui.weak("After port opens runs after the boot delay on every connection, including automatic reconnects. Include any line endings your device expects.");
                });
            });
            ui.add_space(4.);
            ui.strong("Preview");
            let preview = self
                .compiled
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|t| t.render(&frames.borrow()).map_err(|e| e.to_string()));
            egui::Frame::new()
                .fill(theme::FIELD)
                .inner_margin(10)
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    match preview {
                        Ok(text) => {
                            ui.monospace(text.escape_default().take(320).collect::<String>());
                            ui.label(
                                RichText::new(
                                    text.bytes()
                                        .take(96)
                                        .map(|b| format!("{b:02X}"))
                                        .collect::<Vec<_>>()
                                        .join(" "),
                                )
                                .monospace()
                                .color(theme::MUTED),
                            );
                            ui.small(format!(
                                "{} bytes per message · {} bytes/s at the configured rate",
                                text.len(),
                                text.len() * self.config.frequency_hz as usize
                            ));
                        }
                        Err(error) => {
                            ui.colored_label(theme::ERROR, error);
                        }
                    }
                });
        });
        let recent = self.monitor.recent();
        if !recent.is_empty() {
            theme::card(ui, |ui| {
                theme::section(ui, "Recent traffic and events");
                for entry in recent.iter().take(4) {
                    ui.monospace(entry);
                }
            });
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_uses_current_position_after_deletion() {
        let mut devices: Vec<_> = [1, 2, 28]
            .into_iter()
            .map(|id| {
                DevicePanel::new(
                    id,
                    Device {
                        name: format!("Device {id}"),
                        ..Device::default()
                    },
                )
            })
            .collect();
        devices.remove(1);
        assert!(devices[0].label(0).starts_with("1 · Device 1 · "));
        assert!(devices[1].label(1).starts_with("2 · Device 28 · "));
    }
}
