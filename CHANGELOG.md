# Changelog

## 0.3.3

- Show actionable live telemetry connection messages and keep technical details in Application events. Simplify the status bar to connection state and input rate.
- Enable system clipboard shortcuts, with a show-passphrase option for copying from the masked field.
- Add per-device TX logging controls and a global diagnostic log clear.
- Forward selected discrete live game events as serial lines.
- Keep a copyable registry of observed live field paths and types for offline reference. Refresh it when the bundled telemetry schema changes.
- On Windows, bring the existing SCTA window forward when launching the app again, including from the tray.

## 0.3.2

- Add an optional device ready line so the opening command waits for firmware startup after each serial connection or reconnect. Show the number of opening messages written for each device.

- Serialize Windows credential store access to prevent concurrent calls from losing saved passphrase updates or removals.

- Update the desktop UI to eframe 0.38, including background polling while the window is hidden.

## 0.3.1

- Fix **Exit SCTA** in the Windows tray so the app shuts down while its window is hidden.

## 0.3.0

- Check for stable Windows releases in SCTA and download a verified installer for installed copies.
- Add a per-user Windows installer, with shortcuts and optional removal of saved settings and the telemetry passphrase on uninstall.
- Restore the last serial connection choices and start live telemetry automatically when the passphrase is saved.
- Retry unavailable live telemetry every five seconds and keep SCTA running in the Windows notification area when minimized.
- Discover the live game's supported actions and let enabled serial devices trigger taps and holds.
- Use a charcoal and orange desktop theme with sidebar navigation and a full-width Actions list.
- Optionally remember the game passphrase in the operating system credential store.
- Add, configure, connect and remove serial devices independently. Each instrument uses the same telemetry source and keeps its own settings across launches.
- Show incoming diagnostic lines and RX byte counts per device. A received-only history keeps replies visible during continuous telemetry output.
- Keep active and retrying sessions from competing for the same physical port.

## 0.2.0

- Retry failed serial connections on the configured port with cancellable backoff.
- Send optional opening and graceful closing message blocks. A per-device delay accommodates boards that reset when their port opens.
- Preserve existing serial templates and port settings when loading v0.1 configuration files.

## 0.1.0

- Added a Rust 2024 workspace with shared snapshots, template evaluation, telemetry sources, serial output and an egui desktop app.
- Integrated the official 5.0.4 telemetry stream, passphrase authentication, descriptor-based field discovery, reconnect handling and freshness checks.
- Added simulated instruments, a mock recorder and independent periodic native serial output.
- Added searchable properties, byte previews, bounded diagnostics and versioned atomic JSON settings.
