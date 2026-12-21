# Telemetry

The client targets SDK tag `sc-5.0.4`, commit `6142464dc436238ea2b69ba714de5605272742ea`, identified from the official download page and verified against the SDK release tags. It vendors the two original schema files with their upstream licence and notice. Re-check compatibility when changing game versions.

Tonic builds the client for `sc.game.telemetry.v1.GameTelemetryService/TelemetryStream`. Each stream request includes the game's documented case-sensitive bearer metadata. The client opens a single stream. With **Live game** and **Remember passphrase** saved, SCTA loads the credential and starts the live source on launch. It retries five seconds after a retryable failure. Authentication failures and incompatible RPCs require user intervention.

A descriptor set generated at build time drives field discovery. SCTA flattens present submessages using original snake_case field names and indexes repeated elements starting at zero. The explorer displays scalar types and symbolic enum values. A missing optional/message field has no entry. Scalar defaults in a present proto3 message are valid zero, empty string or false. Each revision of a tracked contract retains its last supplied details within a session.

Only a new frame sequence advances freshness and the measured input frequency. After two seconds without a new frame, previews and serial templates treat referenced values as stale. After ten seconds without a message the client reopens the stream. Disconnection clears the snapshot. Discrete events are copied to the bounded monitor on arrival, independently of serial frequency.

Game actions require **Game Telemetry Actions** to be enabled in Star Citizen. On each live connection, SCTA calls `ListTriggerableActions` and caches the action IDs, categories and hold flags in memory. The list is fetched alongside the telemetry stream. A failed list request leaves telemetry running and reports the error in **Actions**. The cache is cleared on disconnect and fetched again on reconnect. SCTA uses the current session's bearer metadata for both the catalog and `TriggerGameAction` calls.


**Live properties** shows the current snapshot. **Observed fields** lists paths and types seen from the live game, including when disconnected. Click a path in either view to copy it. The registry stores no values and excludes simulator fields. It is keyed to the bundled gRPC schema because the stream does not report a remote API or game build version. When SCTA ships a changed schema, it clears the old registry and learns fields from new live frames.

Sources: [RSI telemetry guide](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/telemetry/), [downloads](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/download/), [API reference](https://developers.robertsspaceindustries.com/sc/sdk/5.0.0/api/), [pinned SDK](https://github.com/cig-oss/starcitizen-sdk/tree/sc-5.0.4).
