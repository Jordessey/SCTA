# Serial devices

Each connection runs an independent Tokio task. At the configured 1–60 Hz it renders the latest snapshot, writes a complete message and increments counters only after the write succeeds. Missed ticks are skipped. An I/O failure closes the port. With automatic reconnection enabled, the worker retries the configured port after 1, 2, 4, 8, 16 and then 30 seconds between failed open attempts. Successful opens reset the backoff. Manual disconnect and app exit cancel future attempts. An interrupted write can leave a partial message on the wire.

After each open, SCTA waits the optional boot delay (0–30 seconds), sends the opening block once, then starts periodic messages. On a deliberate disconnect or normal application exit, SCTA finishes the in-flight write, attempts the closing block once, waits briefly for the serial output queue to drain and releases the port. An unexpected USB loss skips the closing block. A later reconnect starts a new session with its own opening block and the latest telemetry.

Both blocks use the periodic template syntax below, including explicit line endings and optional fallbacks. Empty blocks send zero bytes. If a block references unavailable telemetry, it is skipped and logged. For reset or initialization commands that should work with the game offline, use a literal block. The host can report a write but has no acknowledgement that the firmware executed a command. Older settings start with empty blocks, zero boot delay and automatic reconnection enabled.

Each device uses 8N1, no flow control and UTF-8. ASCII templates and ASCII values therefore produce ASCII bytes. There is no implicit header, separator or line ending. Empty output is skipped.

| Syntax | Result |
| --- | --- |
| `{path}` | Current property as text. Booleans are `true` or `false`. |
| `{path:0}` | Round to a whole number. Integer values retain their full precision. |
| `{path:0.00}` | Two decimal places with a period. Up to nine places are supported. |
| `{path:0.0\|NA}` | Emit the literal fallback `NA` for a missing, stale or disconnected field. |
| `{{` and `}}` | Literal braces. |
| `\r`, `\n`, `\t`, `\\` | Carriage return, line feed, tab and backslash. |

A missing value without a fallback or an invalid format suppresses the complete message. Preview reports the reason. The worker logs repeated identical errors once until a successful evaluation. Templates are compiled on edit and on connection. The preview shows escaped text and up to 96 encoded bytes. The bounded monitor keeps the newest 128 entries. The test recorder keeps the newest 32 writes.

Example: `G={sim.gear}\r\n` evaluates to hex `47 3D 66 61 6C 73 65 0D 0A` when the simulated gear is false.

[SimHub custom serial devices reference](https://github.com/SHWotever/SimHub/wiki/Custom-serial-devices)

## Incoming diagnostics

SCTA starts reading when a native port opens, including during the boot delay. LF, CR and CRLF delimit messages. SCTA joins fragments across reads, displays a final fragment after 250 ms of input silence or when the session ends, and ignores empty lines. Each line retains its first 256 bytes. Invalid UTF-8 is displayed with replacement characters and control characters are escaped. The RX byte counter includes delimiters and discarded bytes.

Each device retains 128 recent traffic and connection events and a separate history of 128 received messages. Both are in memory. RX text is displayed as diagnostic data. Counters span automatic reconnects and restart on a manual connection.
