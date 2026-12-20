# Security policy

## Reporting a vulnerability

Use GitHub's [Report a vulnerability](https://github.com/Jordessey/SCTA/security/advisories/new) form to report suspected security problems privately. Sign in to GitHub and provide the affected SCTA version, a description of the impact and steps to reproduce. Reports go to the repository's security advisory process.

Keep vulnerability details and sensitive information out of public issues and pull requests. Remove telemetry passphrases, credentials and personal information from attachments. Use the [issue forms](https://github.com/Jordessey/SCTA/issues/new/choose) for ordinary bugs and feature requests.

When possible, check whether the issue also affects the [latest stable release](https://github.com/Jordessey/SCTA/releases/latest). Include your Windows version and whether you use the installer, portable package or a source build. You can report an issue even if you cannot reproduce it on a newer version.

## Response and updates

The maintainer will assess reports and coordinate any fix and disclosure through the private advisory. Response and resolution times depend on maintainer availability and the issue. This policy sets no fixed response deadline or guarantee of fixes for older releases.

## Using SCTA securely

The live game SDK connection uses plaintext gRPC with a telemetry passphrase. Keep the default local-only access when SCTA and the game run on the same computer. Avoid exposing the telemetry service to untrusted networks.

Enable incoming game action commands only for serial devices you trust. Review [serial commands](docs/SERIAL_PROTOCOL.md#game-action-commands) and the [README](README.md) for setup and passphrase storage details.

Get release packages from [GitHub Releases](https://github.com/Jordessey/SCTA/releases) or the [project download page](https://scta.jsharplin.online/#download). The website's [code signing policy](https://scta.jsharplin.online/#code-signing-policy) describes the current signing status.
