# Serial devices

Each connection runs an independent Tokio task. At the configured 1–60 Hz it renders the latest snapshot, writes a complete message and increments counters only after the write succeeds. Missed ticks are skipped. An I/O failure closes the port. With automatic reconnection enabled, the worker retries the configured port after 1, 2, 4, 8, 16 and then 30 seconds between failed open attempts. Successful opens reset the backoff. Manual disconnect and app exit cancel future attempts. An interrupted write can leave a partial message on the wire.

After each open, SCTA waits the optional boot delay (0–30 seconds), sends the opening block once, then starts periodic messages. On a deliberate disconnect or normal application exit, SCTA finishes the in-flight write, attempts the closing block once, waits briefly for the serial output queue to drain and releases the port. An unexpected USB loss skips the closing block. A later reconnect starts a new session with its own opening block and the latest telemetry.

When **Wait for device line** is set on a native port, both the boot delay and an exact, case-sensitive match of a complete incoming line are required. Enter the text without its CR or LF terminator. Either condition may occur first. A reconnect clears the match and a repeated ready line on an already initialized connection does not resend the opening block. The mock recorder uses the delay alone.

Both blocks use the periodic template syntax below, including explicit line endings and optional fallbacks. Empty blocks send zero bytes. Properties that are unavailable when a block is sent render as `null` by default. The host can report a write but has no acknowledgement that the firmware executed a command. Older settings start with empty blocks, zero boot delay and automatic reconnection enabled.

Each device uses 8N1, no flow control and UTF-8. ASCII templates and ASCII values therefore produce ASCII bytes. There is no implicit header, separator or line ending. Empty output is skipped.

| Syntax | Result |
| --- | --- |
| `{path}` | Current property as text. Booleans are `true` or `false`. |
| `{path:0}` | Round to a whole number. Integer values retain their full precision. |
| `{path:0.00}` | Two decimal places with a period. Up to nine places are supported. |
| `{path:0.0\|NA}` | Emit the literal fallback `NA` when the property cannot supply a valid value for the placeholder. |
| `{{` and `}}` | Literal braces. |
| `\r`, `\n`, `\t`, `\\` | Carriage return, line feed, tab and backslash. |

Each placeholder emits the lowercase text `null` when its property is missing, telemetry is stale or disconnected, a float is non-finite, or a numeric format is applied to a nonnumeric value. An explicit fallback takes precedence, and an empty fallback such as `{path|}` emits no bytes for that placeholder. The rest of the message is rendered as usual.

Templates are compiled on edit and on connection. The preview shows syntax errors, or escaped text and up to 96 encoded bytes for a rendered message. The worker logs repeated identical render errors once until a successful evaluation. The bounded monitor keeps the newest 128 entries. The test recorder keeps the newest 32 writes.

When the simulated gear is false, `G={sim.gear}\r\n` renders as `G=false\r\n`, with hex bytes `47 3D 66 61 6C 73 65 0D 0A`. When the gear property is unavailable, the same template renders as `G=null\r\n`.

[SimHub custom serial devices reference](https://github.com/SHWotever/SimHub/wiki/Custom-serial-devices)

## Incoming diagnostics

SCTA starts reading when a native port opens, including during the boot delay. LF, CR and CRLF delimit messages. SCTA joins fragments across reads, displays a final fragment after 250 ms of input silence or when the session ends, and ignores empty lines. Each line retains its first 256 bytes. Invalid UTF-8 is displayed with replacement characters and control characters are escaped. The RX byte counter includes delimiters and discarded bytes.

Each device retains 128 recent traffic and connection events and a separate history of 128 received messages. Both are in memory. Counters span automatic reconnects and restart on a manual connection.

## Forwarded game events

In the serial device's **Forward game events** section, select the live events to send to that device. Each selected occurrence is sent as `EVENT <type>\n` using the SDK enum name. For example, entering a seat sends `EVENT GAME_EVENT_TYPE_ACTOR_ENTER_SEAT\n`. The SDK currently defines player spawn, death, seat entry, seat exit, respawn and downed. Forwarding is off by default.

Events are separate from periodic templates and start after device initialization. Events that arrive while a device is disconnected or waiting for initialization are not replayed. A slow device can miss events if it falls behind the bounded queue. Check **Device traffic** for a notice. Disable **Log outgoing serial messages** to suppress successful TX entries while preserving sends, counters, incoming diagnostics and connection errors.

## Game action commands

Enable **Game Telemetry Actions** in Star Citizen. In SCTA, connect the **Live game** source and enable **Accept game action commands** on the device before connecting it. The device setting is off by default. The **Actions** tab shows the action IDs reported by the current game session.

| Incoming line | Result |
| --- | --- |
| `ACTION <id>` | Tap the action. |
| `ACTION <id> <hold_ms>` | Hold a holdable action for 1–10,000 ms. A duration of 0 sends a tap. |

Use the exact action ID and end the command with LF, CR or CRLF. SCTA accepts complete UTF-8 command lines up to 256 bytes after the boot delay. Other incoming text and lines that time out or are truncated remain diagnostic data. Each device can have one action request in progress. Additional commands received while it is pending are dropped and logged.

See the request and its outcome in **Diagnostics → Device traffic** with **Received only** unchecked. The game decides whether the current seat, menu or other context permits the action. Commands are sent once and discarded when the live session ends.
