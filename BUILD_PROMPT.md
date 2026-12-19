# Star Citizen Telemetry Agent (SCTA) — Initial Development Prompt

## 1. Project objective

Develop a lightweight, standalone desktop application called **Star Citizen Telemetry Agent (SCTA)** using Rust and egui.

The application's primary purpose is to collect telemetry from Star Citizen's official gRPC API and redistribute that telemetry to multiple serial-connected hardware devices using user-defined serial strings.

The application should effectively replicate the core functionality of SimHub's Custom Serial Devices feature, but be purpose-built for Star Citizen.

The intended audience is technically minded users, cockpit builders, electronics enthusiasts and developers creating custom hardware integrations using Arduino, ESP32, Teensy, Raspberry Pi Pico and similar microcontrollers.

Prioritise functionality, reliability, performance, maintainability and low resource consumption over visual polish.

## 2. Core development principles

- Use Rust for the entire application.
- Use egui and eframe for the desktop interface.
- Target Windows 10 and Windows 11 x64 initially.
- Maintain cross-platform compatibility where practical.
- Avoid Electron, WebView and browser-based interfaces.
- Avoid unnecessary external runtime dependencies.
- Aim for portable, standalone executable distribution.
- Keep CPU, GPU and memory consumption as low as reasonably possible.
- Use asynchronous, event-driven processing.
- Avoid busy polling and unnecessary memory allocations.
- Keep the graphical interface independent of the underlying telemetry and serial processing engines.
- Prefer straightforward, maintainable implementations over premature optimisation or unnecessary abstractions.
- Use stable Rust and established libraries.
- Do not introduce unsafe Rust unless absolutely necessary and explicitly documented.
- Do not use game memory reading, injection, reverse engineering or unofficial telemetry extraction methods.

## 3. Proposed technology stack

Use the following libraries where appropriate:

| Component | Library |
|---|---|
| Desktop GUI | egui / eframe |
| Asynchronous runtime | tokio |
| gRPC communication | tonic |
| Protocol Buffers | prost |
| Protobuf reflection | prost-reflect |
| Serial communication | tokio-serial / serialport |
| Configuration | serde / serde_json |
| Expression engine | rhai |
| Logging | tracing / tracing-subscriber |
| Error handling | thiserror / anyhow |
| System tray | tray-icon |
| Credential storage | keyring |
| Application directories | directories |

Verify current stable versions, compatibility and licensing before selecting dependencies.

Do not introduce dependencies before they are required.

## 4. Reference documentation

Use the official Star Citizen SDK and Protobuf definitions as the authoritative source for telemetry implementation.

Official SDK:

https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/

SDK downloads:

https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/download/

API reference:

https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/api/

SimHub Custom Serial Devices reference:

https://github.com/SHWotever/SimHub/wiki/Custom-serial-devices

Review these resources before implementing the corresponding functionality.

Do not invent Protobuf definitions, API methods, telemetry property names or authentication mechanisms.

Treat the published SDK version as a starting point and verify the latest available compatible version.

## 5. Application architecture

Structure the application as a modular Rust Cargo workspace.

Proposed directory structure:

```text
StarCitizenTelemetryAgent/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── CHANGELOG.md
├── .gitignore
│
├── crates/
│   ├── scta-core/
│   ├── scta-telemetry/
│   ├── scta-serial/
│   ├── scta-expressions/
│   └── scta-desktop/
│
├── proto/
├── profiles/
├── assets/
├── docs/
│   ├── ARCHITECTURE.md
│   ├── DEVELOPMENT.md
│   ├── TELEMETRY.md
│   └── SERIAL_PROTOCOL.md
│
└── tests/
```

### scta-core

Responsible for:

- Shared application data structures.
- Telemetry snapshots.
- Property representation.
- Application configuration.
- Device configuration.
- Application events.
- Shared error types.
- Application lifecycle management.

### scta-telemetry

Responsible for:

- Connecting to Star Citizen's official gRPC API.
- Authentication.
- Receiving and decoding telemetry.
- Automatic reconnection.
- Connection state management.
- Protobuf reflection.
- Telemetry property discovery.
- Telemetry availability and freshness.
- Publishing telemetry updates to the shared telemetry store.

### scta-serial

Responsible for:

- Serial port discovery.
- Serial port configuration.
- Serial device lifecycle management.
- Independent asynchronous device workers.
- Serial message scheduling.
- Serial transmission and reception.
- Automatic device reconnection.
- Serial traffic monitoring.
- Transmission statistics.
- Backpressure and error handling.

### scta-expressions

Responsible for:

- Serial message template parsing.
- Telemetry property substitution.
- Numeric and string formatting.
- Conditional expressions.
- User-defined calculated properties.
- Optional Rhai scripting.
- Expression validation.
- Expression execution limits.

### scta-desktop

Responsible for:

- egui application interface.
- Telemetry monitoring.
- Device configuration.
- Message editing.
- Application settings.
- Diagnostics.
- System tray integration.
- Coordinating the underlying application services.

Avoid circular dependencies between crates.

The telemetry, serial and expression engines must not depend on egui.

The application should eventually be capable of operating in a headless mode without requiring architectural changes.

## 6. Telemetry engine requirements

Implement a single shared connection to Star Citizen's gRPC telemetry service.

The application must not establish separate game connections for each serial device.

Support:

- Configurable server address and port.
- Authentication using the official API mechanism.
- Automatic connection and reconnection.
- Configurable reconnection backoff.
- Connection status reporting.
- Telemetry stream frequency measurement.
- Graceful shutdown.
- Detection of stale telemetry.
- Detection of unavailable telemetry.
- Dynamic telemetry property discovery.

Use the official Protobuf descriptors to discover and expose available telemetry fields wherever practical.

Preserve original telemetry property paths and data types.

Support nested messages, repeated fields, enumerations, numeric values, strings and boolean values.

Where useful, introduce friendly aliases without removing access to the original properties.

Clearly distinguish between:

- Valid telemetry.
- Unavailable telemetry.
- Stale telemetry.
- Disconnected telemetry.
- Numeric zero.
- Boolean false.

Never silently substitute unavailable telemetry with zero unless explicitly configured.

Use a thread-safe telemetry snapshot or equivalent mechanism that allows multiple serial workers to access current telemetry without excessive locking or copying.

Treat continuous telemetry and discrete events differently where required to avoid losing important events.

Do not assume that the telemetry stream operates at a fixed frequency.

## 7. Serial device engine

Support multiple simultaneous serial devices.

Each device must operate independently so that a slow, disconnected or malfunctioning device cannot interrupt other devices or the telemetry engine.

Each device should support:

- User-defined device name.
- Enabled or disabled state.
- COM port selection.
- Baud rate.
- Data bits.
- Stop bits.
- Parity.
- Flow control.
- DTR and RTS configuration.
- Character encoding.
- Automatic reconnection.
- Configurable connection delay.
- Multiple independent serial messages.
- Connection messages.
- Graceful disconnection messages.
- Game connection and disconnection messages.
- Manual message transmission.
- Incoming and outgoing serial monitoring.

Support standard serial baud rates and custom baud rates where supported by the operating system and hardware.

Do not enforce any particular serial message protocol.

Users must have complete control over:

- Message headers.
- Message delimiters.
- Message terminators.
- Newline characters.
- Carriage returns.
- Property formatting.
- Message contents.

Do not automatically append newline characters or other delimiters.

Use bounded queues and appropriate backpressure handling.

For continuous state updates, prefer the latest available value over accumulating obsolete messages.

Preserve the ordering of messages that must be delivered sequentially.

## 8. Custom serial messages

Each serial device must support multiple independently configured messages.

Each message should contain:

- Unique identifier.
- User-defined name.
- Enabled or disabled state.
- Message template or expression.
- Transmission mode.
- Update frequency.
- Optional transmission condition.
- Unavailable telemetry handling policy.

Support the following transmission modes:

1. Periodic transmission.
2. Transmission when the evaluated message changes.
3. Once per serial device connection.
4. On game connection.
5. On game disconnection.
6. Manual transmission.

Additional event-driven modes can be introduced later.

Allow message frequencies to be configured independently of the incoming telemetry frequency.

Higher transmission frequencies must not be presented as higher telemetry acquisition frequencies.

Use monotonic timing for message scheduling.

Avoid unnecessary catch-up transmissions after scheduler delays.

## 9. Message template engine

Implement a lightweight template engine before introducing full scripting support.

Example template syntax:

```text
SPD={Ship.Speed:0.0};ALT={Ship.Altitude:0}\n
```

Additional examples:

```text
FUEL:{Ship.FuelPercent:0}\n
```

```text
GEAR={Ship.LandingGear}\r\n
```

These property names are illustrative aliases and must not be treated as verified Star Citizen API fields.

The template engine should support:

- Telemetry property substitution.
- Integer formatting.
- Decimal precision.
- Boolean formatting.
- String values.
- Enumerations.
- Escaped characters.
- Literal braces.
- Configurable fallback values.
- Validation of property references.
- Meaningful error messages.

Use consistent, locale-independent numeric formatting by default.

Parse and validate templates when they are created or modified rather than repeatedly parsing them for every transmission.

Provide a live message preview.

The preview should display both the human-readable message and, where useful, the actual transmitted bytes.

Invalid templates must not crash the application or interrupt other messages.

## 10. Advanced expressions

Introduce Rhai scripting after the basic template engine is operational.

The expression engine should eventually support:

- Mathematical calculations.
- Unit conversions.
- Conditional logic.
- Boolean operations.
- String concatenation.
- Value scaling.
- Value clamping.
- User-defined calculated properties.

Example expression:

```rust
let speed_kmh = Ship.Speed * 3.6;
let gear = if Ship.LandingGear { 1 } else { 0 };

`SPD:${speed_kmh};GEAR:${gear}`
```

The exact scripting API and property access syntax must be documented and validated during implementation.

Compile expressions once and reuse compiled expressions where practical.

Restrict script execution time, operation count and memory usage.

Scripts must not have unrestricted access to:

- The filesystem.
- The operating system.
- Network connections.
- Other processes.
- Application credentials.

A failing expression must not affect other expressions or serial devices.

Direct compatibility with SimHub's NCalc or JavaScript expressions is not an initial requirement.

## 11. Graphical user interface

Use egui to create a simple, functional, technical desktop interface.

Use a consistent dark theme by default.

Prioritise:

- Readability.
- Clear application state.
- Responsive controls.
- Straightforward navigation.
- Efficient use of screen space.
- Useful diagnostic information.

Avoid unnecessary animations, graphical effects and decorative elements.

### Overview

Display:

- Game connection status.
- Telemetry server address.
- Measured telemetry frequency.
- Last telemetry update.
- Number of available properties.
- Number of configured serial devices.
- Number of connected serial devices.
- Transmission statistics.
- Recent errors.

### Telemetry explorer

Provide:

- Searchable telemetry property list.
- Hierarchical property browsing.
- Current property values.
- Property data types.
- Property availability.
- Property freshness.
- Raw property paths.
- Friendly aliases where available.
- Copy property path functionality.

Avoid rendering thousands of unnecessary rows simultaneously.

### Serial devices

Provide:

- Device list.
- Add, edit, duplicate and remove device functionality.
- Device enable and disable controls.
- Serial port selection.
- Serial configuration.
- Connection status.
- Message configuration.
- Device transmission statistics.
- Manual connection and disconnection.

### Message editor

Provide:

- Message name.
- Message template editor.
- Transmission mode.
- Frequency configuration.
- Property insertion.
- Validation feedback.
- Live message preview.
- Manual test transmission.
- Estimated serial bandwidth usage.

### Diagnostics

Provide:

- Application event log.
- gRPC connection events.
- Serial connection events.
- Incoming serial data.
- Outgoing serial data.
- Message validation errors.
- Filtering by device and log level.

Use bounded log buffers to prevent unlimited memory growth.

### Settings

Provide:

- Game connection configuration.
- Secure authentication configuration.
- Reconnection preferences.
- Logging preferences.
- Application theme.
- System tray preferences.
- Configuration import and export.

System tray integration and Windows startup functionality can be introduced after the core application is stable.

## 12. Configuration management

Use human-readable JSON configuration files.

Support:

- Application configuration.
- Serial device profiles.
- Custom message definitions.
- User-defined properties.
- Configuration versioning.
- Configuration validation.
- Import and export.
- Migration between configuration versions.

Example device profile:

```json
{
  "schemaVersion": 1,
  "name": "Flight Instrument Panel",
  "enabled": true,
  "port": "COM3",
  "baudRate": 115200,
  "dataBits": 8,
  "stopBits": 1,
  "parity": "None",
  "flowControl": "None",
  "autoReconnect": true,
  "encoding": "ASCII",
  "messages": [
    {
      "name": "Flight Instruments",
      "enabled": true,
      "mode": "Periodic",
      "frequencyHz": 20,
      "template": "SPD:{Ship.Speed:0};ALT:{Ship.Altitude:0}\n"
    },
    {
      "name": "Landing Gear",
      "enabled": true,
      "mode": "OnChange",
      "template": "GEAR:{Ship.LandingGear}\n"
    }
  ]
}
```

This is a proposed configuration format, not a final schema.

Store application configuration in the appropriate operating system application data directory.

Support portable configuration storage as a future option.

Use atomic configuration writes to reduce the risk of file corruption.

Never store authentication credentials in exported device profiles.

Use operating system credential storage for persistent secrets.

## 13. Performance objectives

The application is intended to run alongside a resource-intensive game.

Performance is therefore an important design consideration.

Initial aspirational targets:

- Background memory usage below 50 MB.
- Typical background CPU usage below 1% of total system CPU.
- Negligible GPU usage while minimised.
- Internal telemetry processing latency below 5 ms under normal workloads.
- Support for at least 10 simultaneous serial devices.
- Configurable serial transmission frequencies between 1 Hz and 60 Hz.
- No unbounded queues or log buffers.
- No continuous GUI rendering while hidden or minimised.

These are engineering targets rather than guaranteed requirements.

Measure actual performance using release builds and representative workloads.

Do not sacrifice reliability or maintainability solely to achieve arbitrary performance targets.

Document the hardware and workload used for benchmarking.

## 14. Error handling and reliability

The application must gracefully handle:

- Star Citizen not running.
- Star Citizen starting after the application.
- Game crashes.
- Invalid authentication credentials.
- Interrupted telemetry streams.
- API incompatibilities.
- Missing telemetry properties.
- Players entering or leaving vehicles.
- Serial devices being unplugged.
- Serial ports becoming unavailable.
- Serial ports already being in use.
- Invalid message templates.
- Invalid scripts.
- Corrupt configuration files.
- Excessive serial transmission rates.

Use structured errors and logging.

Avoid panics in normal application operation.

Use cancellable asynchronous tasks and graceful shutdown mechanisms.

A disconnection message can only be guaranteed as a best-effort transmission during a graceful shutdown while the serial connection remains available.

Do not claim that a message can be transmitted to physically disconnected hardware.

## 15. Testing and simulation

The application must be testable without requiring Star Citizen or physical serial hardware.

Implement suitable abstractions for:

- Telemetry sources.
- Serial transports.
- Message scheduling.
- Application timing where required.

Provide a simulated telemetry source capable of generating representative changing values.

Support a mock serial transport that records transmitted messages.

Include unit and integration tests covering:

- Template parsing.
- Property substitution.
- Numeric formatting.
- Escaped characters.
- Unavailable telemetry.
- Message scheduling.
- Send-on-change behaviour.
- Configuration serialisation.
- Telemetry state transitions.
- Serial reconnection.
- Queue limits.
- Error isolation.
- Graceful shutdown.

Clearly distinguish simulated telemetry from live game telemetry in the interface.

Consider telemetry recording and playback in later releases.

## 16. Initial development milestone — v0.1.0

Do not attempt to implement the entire application in the first development iteration.

The first milestone should establish a functional vertical slice through the application.

Implement:

1. Cargo workspace and project structure.
2. Shared configuration and telemetry data structures.
3. Official Protobuf integration.
4. Basic gRPC telemetry client.
5. Game connection state management.
6. Shared telemetry store.
7. Basic telemetry property discovery.
8. Simulated telemetry source.
9. Serial port discovery.
10. Basic serial device worker.
11. Simple message template engine.
12. Periodic serial transmission.
13. Basic egui desktop interface.
14. Configuration persistence.
15. Structured logging.
16. Core unit and integration tests.

The initial GUI should allow a user to:

- Configure the game connection.
- Select live or simulated telemetry.
- View available telemetry properties.
- Select a serial port.
- Configure its baud rate.
- Enter a custom serial message template.
- Configure its transmission frequency.
- Preview the generated message.
- Connect and disconnect the serial device.
- Observe transmitted messages and errors.

Design for multiple devices from the beginning, but proving the initial vertical slice with one configured device is sufficient.

## 17. Initial acceptance criteria

The first milestone is considered successful when:

- The Cargo workspace compiles successfully.
- The desktop application launches.
- Simulated telemetry can be generated and displayed.
- The official gRPC client can be configured.
- Live telemetry can be received when a compatible game instance is available.
- Available telemetry properties can be inspected.
- Serial ports can be enumerated.
- A serial device can be configured.
- A custom template can be evaluated against telemetry.
- Generated messages can be previewed.
- Messages can be transmitted at a configurable frequency.
- A mock serial transport can verify transmitted bytes.
- Configuration persists between application launches.
- Connection failures do not crash the application.
- Automated tests pass.

Clearly identify acceptance criteria that cannot be verified without a running game or physical hardware.

Do not claim that untested functionality has been verified.

## 18. Future development roadmap

### v0.2.0 — Serial device management

- Multiple simultaneous serial devices.
- Multiple messages per device.
- Send-on-change transmission.
- Automatic serial reconnection.
- Connection lifecycle messages.
- Device profile import and export.

### v0.3.0 — Advanced properties and expressions

- Rhai scripting.
- Calculated properties.
- Conditional transmissions.
- Advanced property formatting.
- Improved telemetry explorer.

### v0.4.0 — Application integration

- System tray operation.
- Windows startup.
- Improved credential management.
- Performance profiling.
- Enhanced diagnostics.
- Improved configuration migration.

### v1.0.0 — Stable release

- Portable executable distribution.
- Complete documentation.
- Hardware integration examples.
- Tested reconnection behaviour.
- Performance validation.
- Stable configuration schema.

Future functionality may include UDP, MQTT, WebSocket outputs, telemetry recording, playback, headless operation and bidirectional game interaction.

These features are explicitly outside the initial development scope.

## 19. Development workflow

Work incrementally and maintain a compilable codebase wherever possible.

Before implementation:

1. Inspect the existing repository and development environment.
2. Review the official Star Citizen SDK documentation.
3. Inspect the actual Protobuf definitions.
4. Verify dependency compatibility.
5. Identify technical uncertainties and blockers.
6. Establish the initial implementation plan.
7. Document architectural decisions.

During implementation:

- Use idiomatic Rust.
- Use Rust 2024 edition where supported.
- Follow standard Rust naming conventions.
- Run cargo fmt.
- Run cargo clippy.
- Run cargo test.
- Use cargo check regularly.
- Maintain Cargo.lock.
- Document public interfaces where appropriate.
- Avoid unnecessary dependencies.
- Avoid placeholder implementations presented as complete functionality.
- Do not silently change project requirements.
- Do not commit authentication credentials or personal configuration files.
- Keep documentation aligned with implemented functionality.

Where possible, use the following validation commands:

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

Report commands that could not be executed and explain why.

Maintain an architecture document, development notes and a changelog throughout implementation.

Make reasonable minor implementation decisions independently, but explicitly identify assumptions, significant architectural decisions, unresolved issues and deviations from requirements.

## 20. Initial instruction

Begin development of Star Citizen Telemetry Agent v0.1.0.

First inspect the development environment and available official Star Citizen SDK resources.

Establish the project structure and document the architecture.

Implement the smallest functional vertical slice that connects a telemetry source to the template engine and serial transport, with a basic egui interface.

Use simulated telemetry and a mock serial transport to validate the processing pipeline independently of Star Citizen and physical hardware.

Then integrate the official gRPC telemetry source and physical serial transport using verified API definitions.

Do not spend significant time on visual polish.

Do not expand into future roadmap features until the initial milestone is operational.

The primary objective is to establish a reliable, lightweight and extensible foundation for the application.

At the end of each implementation stage, report:

- What was implemented.
- Files created or modified.
- Tests performed.
- Build status.
- Known issues.
- Unverified functionality.
- Architectural decisions.
- Recommended next development step.

Proceed with implementation rather than only providing theoretical recommendations.
