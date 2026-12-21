# Star Citizen Telemetry Agent

SCTA is a standalone Rust desktop application that sends Star Citizen telemetry to cockpit instruments and displays diagnostic replies from each serial device. One game connection feeds all connected instruments. On first launch SCTA starts in simulator mode with serial output disconnected.

## Install or uninstall on Windows

Get `SCTA-Setup-windows-x64.exe` from the [downloads page](https://scta.jsharplin.online/#download). Setup installs SCTA for your Windows account without administrator rights and adds a Start menu shortcut. You can also select a desktop shortcut during setup.

To upgrade, choose **Exit SCTA** from the tray menu if SCTA is running, then run the new installer. To uninstall, exit SCTA and remove **Star Citizen Telemetry Agent** under **Settings → Apps → Installed apps**. Uninstall keeps your settings, saved passphrase and observed-field registry unless you choose to remove them. Installed and portable copies share this data for your Windows account.

The portable ZIP is also available. Extract it before opening `scta-desktop.exe`.

In Windows builds, open **Updates → Check for updates** to check GitHub for a newer stable release. An installed copy can download and verify the installer in SCTA. Choose **Open folder and exit SCTA**, then run the installer from that folder. For a portable copy, use the release notes link to get the new ZIP.

## Try the simulator

1. Start `scta-desktop.exe` on Windows x64, or run `cargo run --locked -p scta-desktop` from a source checkout with stable Rust.
2. Open **Telemetry → Live properties** to see the changing simulator fields. Click a field path to copy it.
3. Open **Serial devices**. Keep the **Mock recorder** port and the default template, or enter `SPEED={sim.speed:0.0}\r\n`. Compare the escaped preview with the hexadecimal byte preview.
4. Choose a transmission frequency from 1 to 60 Hz and click **Connect serial**. The message count, byte count and recent traffic update as SCTA writes. Click **Disconnect serial** before editing that device. Disconnect all devices before changing the telemetry source.
5. Use **Save settings** to retain your selections across launches.

## Connect a game or device

Enable **Game Telemetry** in Star Citizen's **Options → Comms, FOIP, VR & Head Tracking**. Choose **Live game**, enter the game address and telemetry passphrase, then **Apply source**. The default is `127.0.0.1:2942`. The SDK uses plaintext gRPC. Keep its default local-only access when the game and SCTA share a computer.

To connect automatically on startup, select **Live game**, enable **Remember passphrase** and click **Save settings** in the sidebar. SCTA stores the passphrase in Windows Credential Manager, macOS Keychain or the Linux desktop’s Secret Service. If the game is unavailable, SCTA retries after five seconds. Check that the game is running, Game Telemetry is enabled and the address is correct. If the game rejects the passphrase, correct it and click **Apply source** again. The status bar shows the connection state and input rate when measured. Technical details appear under **Diagnostics → Application events**. To remove the saved passphrase, clear **Remember passphrase** and save again.

In **Telemetry → Live properties**, click a path to copy it. For example, `SEQ={header.sequence}\n` sends the game's frame number. Switch to **Observed fields** to find and copy live game paths SCTA has seen before, even after disconnecting or restarting. The simulator uses its own `sim.*` paths. [Field discovery and registry](docs/TELEMETRY.md)

Text fields support normal clipboard shortcuts such as **Ctrl+C** and **Ctrl+V** on Windows. Enable **Show passphrase** if you need to copy the passphrase from its field.

Select a discovered COM port or type its port name and choose the hardware's baud rate. The initial serial format is 8 data bits, no parity, one stop bit, no flow control. SCTA sends exactly the rendered UTF-8 bytes. A 60 Hz output can repeat a slower source's most recent frame.

## Run multiple instruments and read their replies

In **Serial devices**, configure the first instrument and click **Connect serial**. Click **Add device**, give the second instrument a name, select its own port and baud rate, and connect it. Use the device selector to switch between instruments while they keep running. Each has its own template, send rate, connection messages and reconnect settings. **Save settings** retains the full list. Disconnect a device to edit or remove it.

SCTA has no fixed device-count limit. Each physical instrument needs an available serial port. Practical capacity depends on the host, USB connections, baud rates and traffic volume.

In **Diagnostics**, choose **Device traffic**, select an instrument and check **Received only**. For a quick Uno test, use `Serial.println("READY");` in your sketch after `Serial.begin(9600);` and choose 9600 baud in SCTA. Replies are visible even during the open delay. The last 128 received entries are kept per device, so outgoing telemetry cannot displace them. The mock recorder captures outgoing writes only. To reduce log traffic, disconnect the device, turn off **Log outgoing serial messages** and reconnect. This suppresses successful TX log entries while keeping transmissions, counters and incoming diagnostics. **Diagnostics → Clear all logs** clears application events and all device histories.

## Reconnect and send device commands

Select **Automatically reconnect to this port** to recover after unplugging the board. SCTA retries the same configured COM port. **Disconnect serial** also cancels a pending retry.

SCTA remembers each device’s connection choice. Devices left connected or retrying reopen at the next launch. Click **Disconnect serial** to keep that device disconnected on the next launch. The device’s existing reconnect setting controls retries if the port is missing.

Under **Connection messages**, enter one optional block for **After port opens** and one for **Before SCTA disconnects**. For example, a board whose firmware recognizes a line containing `RESET` could use `RESET\n` as its closing block. The Arduino sketch must implement that command. If your board announces readiness, enter its exact line (for example, `READY`) in **Wait for device line**. SCTA waits for that line and the configured boot delay on every open before writing the opening block and starting periodic traffic. Leave the field blank for boards that do not announce readiness. The opening block runs once on startup restore, manual connect and each automatic reopen. **Opening messages written** counts successful nonempty opening writes since the last manual connection or app startup. If the board reboots when the COM port opens, set **After opening, wait** to its boot time before sending the opening block or periodic telemetry.

## Forward live game events to a serial device

Disconnect the device and open **Forward game events** under **Serial devices**. Select the events you want and reconnect. SCTA can send spawn, death, seat entry, seat exit, respawn and downed events. Each selected event is a separate line, such as `EVENT GAME_EVENT_TYPE_ACTOR_ENTER_SEAT\n`. Events that occur while the device is disconnected or waiting for initialization are not replayed. [Event format and delivery](docs/SERIAL_PROTOCOL.md#forwarded-game-events)

## Trigger game actions from a serial device

In Star Citizen, enable **Game Telemetry Actions** under **Options → Comms, FOIP, VR & Head Tracking**. Connect the **Live game** source and open **Actions** to see the IDs the game reports, their categories and whether they support holding. Click an ID to copy its serial command. In **Serial devices**, select **Accept game action commands** for the device before connecting it.

Have the device send a line such as `ACTION v_invoke_ping` when its button is pressed, if that action appears in your catalog. For Arduino, `Serial.println("ACTION v_invoke_ping");` sends the command and its line ending. See the request and game result in **Diagnostics → Device traffic**. [Serial action protocol](docs/SERIAL_PROTOCOL.md#game-action-commands)

## Data and support

On Windows, minimizing SCTA sends it to the notification area while telemetry and serial devices keep running. Click the SCTA tray icon or launch SCTA again to restore the existing window. Its right-click menu offers **Open SCTA** and **Exit SCTA**.

Live telemetry values stay in memory and are sent to the local serial outputs you select. SCTA stores observed live field paths and types in `telemetry-fields.json` next to settings. The registry stores no values and rebuilds when the bundled gRPC schema changes. Closing SCTA clears the diagnostic history and in-memory game passphrase. Settings JSON contains the source, socket address, whether to remember the passphrase and the settings for each device. The passphrase itself is stored in the OS credential store only when you opt in. **Save settings** shows the settings file path. The app sends no analytics. Choosing to check for or download an update makes an HTTPS request to GitHub without sending telemetry, device settings or your passphrase.

This independent project uses unchanged schemas from Cloud Imperium Games. The SDK licence and upstream notice are in [proto](proto/). This project is not endorsed by Cloud Imperium Games or Roberts Space Industries. For project support or privacy questions, contact the maintainer through [the repository](https://github.com/Jordessey/SCTA).

[Architecture](docs/ARCHITECTURE.md) · [Development and validation](docs/DEVELOPMENT.md) · [Telemetry](docs/TELEMETRY.md) · [Serial templates](docs/SERIAL_PROTOCOL.md) · [Changelog](CHANGELOG.md)
