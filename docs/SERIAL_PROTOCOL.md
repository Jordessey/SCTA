# Serial output

Each connection runs an independent Tokio task. At the configured 1–60 Hz it renders the latest snapshot, writes a complete message and increments counters only after the write succeeds. Missed ticks are skipped. A failed or timed-out write closes that worker. Reconnect manually after correcting the port or cabling. An interrupted write can leave a partial message on the wire.

The editable device uses 8N1, no flow control and UTF-8. ASCII templates and ASCII values therefore produce ASCII bytes. There is no implicit header, separator or line ending. Empty output is skipped.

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
