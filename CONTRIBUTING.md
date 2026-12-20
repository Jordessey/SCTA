# Contributing to SCTA

Bug reports, feature suggestions, documentation improvements and code contributions are welcome.

## Before starting

Read the [README](README.md) for setup and usage. Search [existing issues](https://github.com/Jordessey/SCTA/issues) and [pull requests](https://github.com/Jordessey/SCTA/pulls) before opening a new one. For a substantial feature or a change to a public protocol, open a feature request first to discuss the use case and approach.

Use the [issue forms](https://github.com/Jordessey/SCTA/issues/new/choose) for bugs and feature requests. Include the SCTA version, Windows version, reproduction steps and relevant device details when reporting a bug.

Report suspected vulnerabilities through the private route described in [SECURITY.md](SECURITY.md).

## Development setup

Fork the repository, create a branch from current `main`, and keep each PR focused on one change. Read the [architecture](docs/ARCHITECTURE.md) and [development guide](docs/DEVELOPMENT.md) for crate responsibilities, build prerequisites, validation and packaging.

Use stable Rust. Windows builds use the MSVC toolchain and Visual Studio C++ build tools. The build supplies its own protobuf compiler.

From the repository root, run the checks relevant to your change. For Rust changes, run the following commands.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace --release
```

The development guide also covers running SCTA locally with the simulator. Public release packages currently target Windows x64.

## Testing and documentation

Add or update tests for changed behaviour where practical. Describe what you tested and any checks you could not perform.

Keep automated, simulator, virtual serial port and physical hardware results explicit. A simulator run does not establish live game compatibility. For hardware tests, record the OS, game build if applicable, board, baud rate, template and observed result. Follow the acceptance checks in the development guide for reconnect, startup, tray or installer changes.

Update the relevant documentation when changing settings, templates, serial commands or visible behaviour. Include screenshots for UI changes when useful.

## Submitting a pull request

Explain the problem, the resulting behaviour and any related issue. Include your validation results and any limitations so the maintainer can decide whether live game or hardware testing is needed. The Windows workflow runs verification and builds test packages for PRs.

Remove telemetry passphrases and personal information from logs and screenshots before posting them.

SCTA application code is covered by the [MIT licence](LICENSE). The bundled Star Citizen SDK schemas have separate terms in [proto/LICENSE](proto/LICENSE) and notices in [proto/NOTICE](proto/NOTICE). Preserve these files and check dependency licences when adding or updating dependencies.
