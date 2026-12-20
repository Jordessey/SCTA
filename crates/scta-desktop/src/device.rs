use eframe::egui::{self, Color32};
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
        ui.add_enabled_ui(!busy, |ui| {
            let device = &mut self.config;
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
            ui.add_enabled(
                device.port != MOCK_PORT,
                egui::Checkbox::new(&mut device.accept_game_actions, "Accept game action commands"),
            )
            .on_hover_text("Allow this device to send ACTION commands to the live game.");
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
                .add_enabled(!scanning, egui::Button::new("Refresh ports"))
                .clicked()
            {
                action = DeviceAction::Scan;
            }
            ui.separator();
            ui.label("Message template");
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
        });
        ui.label("Preview");
        let preview = self
            .compiled
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|t| t.render(&frames.borrow()).map_err(|e| e.to_string()));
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
                    text.len() * self.config.frequency_hz as usize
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
            action = DeviceAction::Connect;
        }
        if let Some(w) = &self.worker {
            let s = w.stats.borrow();
            ui.label(format!(
                "{}  ·  {} TX messages  ·  {} TX bytes  ·  {} RX bytes",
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
                s.bytes,
                s.received_bytes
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
