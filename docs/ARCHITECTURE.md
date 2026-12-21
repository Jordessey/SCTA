# Architecture

One source task publishes immutable frames through Tokio watch. Each device owns its writer and monotonic timer and borrows the latest frame on demand. A delayed writer cannot queue obsolete frames or block the source. A bounded monitor records recent traffic. The live source logs discrete game events as they arrive and publishes them on a bounded broadcast channel. Each initialized serial session subscribes if it has selected events and writes matching events alongside its periodic messages. A reconnect subscribes again without replaying previous events.

The core crate owns typed snapshot values, connection state, configuration, diagnostics and the persistent field registry. The registry stores live paths and types keyed to the bundled gRPC descriptor. Expressions compile templates independently of transport. Telemetry adapts the simulator and the official streaming service to the same snapshot. Serial schedules rendered messages against either a mock recorder or a native serial stream. Only desktop depends on eframe. The GUI edits settings, previews the same compiled syntax and owns the lifetime of source and device tasks.

The desktop owns a list of device panels. Each panel holds its own configuration, worker handle, preview and bounded diagnostic histories. The selected panel controls what is displayed while all active workers continue independently. Simulated fields use a separate namespace. The desktop prevents two active or retrying workers from claiming the same physical port.

Game passphrases stay in memory by default. With **Remember passphrase** enabled, the desktop stores the passphrase and its endpoint in the OS credential store and records the opt-in in settings JSON. A saved passphrase is loaded only for its saved endpoint. Credential and settings I/O run off the UI thread.

Each serial worker owns its reconnect loop. A successful open starts a new session on the configured port. Opening, periodic and closing writes share one writer, and the stop signal interrupts reconnect waits. The same task reads and frames incoming diagnostic text and detects a lost port even when a template produces no periodic bytes.

The desktop persists explicit serial connection choices independently of unsaved telemetry edits. Shutdown closes serial sessions while retaining the choices to restore at startup. On Windows the tray handler can restore the window when the app is launched again. Exit uses the same application shutdown path as the window close button.

The live source owns the game action catalog and its authenticated client. Serial devices with action commands enabled dispatch complete lines through that client and continue exchanging serial data while the action RPC runs. Each port has one in-flight action and no action backlog. Closing the serial session cancels its pending request.
