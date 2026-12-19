# Star Citizen Telemetry Agent

SCTA v0.1.0 is a standalone Rust desktop application for sending telemetry to a cockpit instrument over a serial port. The first milestone provides one editable device and one periodic UTF-8 message. It starts in simulator mode with serial output disconnected.

## Try the simulator

1. Start `scta-desktop.exe` on Windows x64, or run `cargo run --locked -p scta-desktop` from a source checkout with stable Rust.
2. Open **Telemetry** to see the changing simulator fields. Click a field path to copy it.
3. Open **Serial device**. Keep the **Mock recorder** port and the default template, or enter `SPEED={sim.speed:0.0}\r\n`. Compare the escaped preview with the hexadecimal byte preview.
4. Choose a transmission frequency from 1 to 60 Hz and click **Connect serial**. The message count, byte count and recent traffic update as SCTA writes. Click **Disconnect serial** before changing the output or source.
5. Use **Save settings** to retain your selections across launches.

## Connect a game or device

Enable **Game Telemetry** in Star Citizen's **Options → Comms, FOIP, VR & Head Tracking**. Choose **Live game**, enter the game address and telemetry passphrase, then **Apply source**. The default is `127.0.0.1:2942`. The SDK uses plaintext gRPC. Keep its default local-only access when the game and SCTA share a computer.

Choose a field from the live explorer. For example, the official 5.0.4 schema defines `header.sequence`, so `SEQ={header.sequence}\n` sends the game's frame number. The simulator uses its own `sim.*` paths.

Select a discovered COM port or type its port name and choose the hardware's baud rate. The initial serial format is 8 data bits, no parity, one stop bit, no flow control. SCTA sends exactly the rendered UTF-8 bytes. A 60 Hz output can repeat a slower source's most recent frame.

## Data and support

Telemetry stays in memory in this application and is sent to the local serial output you select. Closing SCTA clears the diagnostic history and in-memory game passphrase. Settings JSON contains the source, socket address, device and template. **Save settings** shows the file path. Remove that file to restore defaults. The app sends no analytics.

This independent project uses unchanged schemas from Cloud Imperium Games. The SDK licence and upstream notice are in [proto](proto/). This project is not endorsed by Cloud Imperium Games or Roberts Space Industries. For project support or privacy questions, contact the maintainer through [the repository](https://github.com/Jordessey/SCTA).

[Architecture](docs/ARCHITECTURE.md) · [Development and validation](docs/DEVELOPMENT.md) · [Telemetry](docs/TELEMETRY.md) · [Serial templates](docs/SERIAL_PROTOCOL.md) · [Changelog](CHANGELOG.md)
