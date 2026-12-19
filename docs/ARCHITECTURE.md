# v0.1 architecture

One source task publishes immutable frames through Tokio watch. Each device owns its writer and monotonic timer and borrows the latest frame on demand. A delayed writer cannot queue obsolete frames or block the source. A bounded monitor records recent traffic. Discrete game events go to the diagnostic history as they arrive.

The core crate owns typed snapshot values, connection state, configuration and diagnostics. Expressions compile templates independently of transport. Telemetry adapts the simulator and the official streaming service to the same snapshot. Serial schedules rendered messages against either a mock recorder or a native serial stream. Only desktop depends on eframe. The GUI edits settings, previews the same compiled syntax and owns the lifetime of source and device tasks.

The first iteration exposes one editable device and one periodic message. Simulated fields use a separate namespace. Credentials live only in memory. Stage order is workspace and models, simulator and mock pipeline, official RPC and serial adapters, desktop integration, then acceptance tests.
