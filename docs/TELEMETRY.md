# Telemetry

The client targets SDK tag `sc-5.0.4`, commit `6142464dc436238ea2b69ba714de5605272742ea`, identified from the official download page and verified against the SDK release tags. It vendors the two original schema files with their upstream licence and notice. Re-check compatibility when changing game versions.

Tonic builds the client for `sc.game.telemetry.v1.GameTelemetryService/TelemetryStream`. Each stream request includes the game's documented case-sensitive bearer metadata. The client opens a single stream. A passphrase stays in the process and must be entered again after restarting. An authentication failure or incompatible RPC requires user intervention. Transport failures reconnect after 1, 2, 4, up to 30 seconds. A successful session resets the backoff.

A descriptor set generated at build time drives field discovery. SCTA flattens present submessages using original snake_case field names and indexes repeated elements starting at zero. The explorer displays scalar types and symbolic enum values. A missing optional/message field has no entry. Scalar defaults in a present proto3 message are valid zero, empty string or false. Each revision of a tracked contract retains its last supplied details within a session.

Only a new frame sequence advances freshness and the measured input frequency. After two seconds without a new frame, previews and serial templates treat referenced values as stale. After ten seconds without a message the client reopens the stream. Disconnection clears the snapshot. Discrete events are copied to the bounded monitor on arrival, independently of serial frequency.

Sources: [RSI telemetry guide](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/telemetry/), [downloads](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/download/), [API reference](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/api/), [pinned SDK](https://github.com/cig-oss/starcitizen-sdk/tree/sc-5.0.4).
