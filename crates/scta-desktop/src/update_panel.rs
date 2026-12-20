use crate::{
    installation, theme,
    updates::{self, Check, Release},
};
use anyhow::Result;
use eframe::egui;
use std::path::PathBuf;
use tokio::sync::oneshot::{self, error::TryRecvError};

enum Finished {
    Check(Check),
    Download(PathBuf),
}

pub struct UpdatePanel {
    installed: bool,
    release: Option<Release>,
    download_folder: Option<PathBuf>,
    pending: Option<oneshot::Receiver<Result<Finished>>>,
    status: String,
}

impl UpdatePanel {
    pub fn new() -> Self {
        Self {
            installed: installation::is_installed(),
            release: None,
            download_folder: None,
            pending: None,
            status: String::new(),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll();
        ui.label(format!("Current version {}", env!("CARGO_PKG_VERSION")));
        ui.weak("Update checks use the public SCTA releases on GitHub.");
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::Button::new("Check for updates"),
                )
                .clicked()
            {
                self.release = None;
                self.download_folder = None;
                self.start(ui.ctx(), "Checking for updates…", || {
                    updates::check().map(Finished::Check)
                });
            }
            ui.hyperlink_to("GitHub Releases", updates::RELEASES);
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        ui.add_space(8.);

        if let Some(folder) = &self.download_folder {
            ui.label("SCTA will exit normally and open the download folder. Run the installer there to finish updating.");
            if ui
                .add(theme::primary("Open folder and exit SCTA"))
                .clicked()
            {
                match installation::open_download_folder(folder) {
                    Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(error) => {
                        self.status =
                            format!("{error}. The installer is saved in {}.", folder.display())
                    }
                }
            }
        } else if let Some(release) = &self.release {
            ui.hyperlink_to(
                format!("Release notes for {}", release.tag),
                release.notes_url(),
            );
            if !self.installed {
                ui.weak("For a portable copy, get the new Windows ZIP from the release page.");
            } else if let Some(installer) = release.installer.clone() {
                if ui
                    .add_enabled(self.pending.is_none(), theme::primary("Download installer"))
                    .clicked()
                {
                    self.start(
                        ui.ctx(),
                        "Downloading and verifying the installer…",
                        move || installer.download().map(Finished::Download),
                    );
                }
            } else {
                ui.weak("Check the release page for Windows packages. No installer with a checksum is available for in-app download.");
            }
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        status: &str,
        work: impl FnOnce() -> Result<Finished> + Send + 'static,
    ) {
        let ctx = ctx.clone();
        let (send, receive) = oneshot::channel();
        match std::thread::Builder::new()
            .name("scta-update".into())
            .spawn(move || {
                let _ = send.send(work());
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.pending = Some(receive);
                self.status = status.into();
            }
            Err(error) => self.status = format!("Could not start the update request: {error}"),
        }
    }

    fn poll(&mut self) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Closed) => Err(anyhow::anyhow!("The update request ended early")),
        };
        self.pending = None;
        self.status = match result {
            Ok(Finished::Check(Check::NoStableRelease)) => {
                "No stable release has been published yet.".into()
            }
            Ok(Finished::Check(Check::Current)) => "SCTA is up to date.".into(),
            Ok(Finished::Check(Check::Available(release))) => {
                let status = format!("SCTA {} is available.", release.tag);
                self.release = Some(release);
                status
            }
            Ok(Finished::Download(folder)) => {
                self.download_folder = Some(folder);
                "The installer was verified and saved to Downloads.".into()
            }
            Err(error) => error.to_string(),
        };
    }
}
