<p align="center">
  <img src="assets/icon/porthmos.svg" alt="Porthmos icon" width="128" height="128">
</p>

# Porthmos

[![CI](https://github.com/Smyrnis/porthmos/actions/workflows/ci.yml/badge.svg?branch=development)](https://github.com/Smyrnis/porthmos/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Smyrnis/porthmos?label=release)](https://github.com/Smyrnis/porthmos/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A dual-panel file manager: local files
in one panel, a remote connection in the other, with saved connection
profiles, background transfers, search, folder sync and in-place editing. It
talks SFTP, SCP, FTP and FTPS, WebDAV and S3-compatible storage.

> [!WARNING]
> Porthmos is under development.

## Highlights

- Dual-panel browser with several connections open at once
- SFTP, SCP, FTP/FTPS, WebDAV and S3-compatible storage
- Background transfers that queue, run in parallel and resume
- Folder sync (with mirroring), folder compare, remote editing in your own
  editor, search and a command palette
- Jump hosts, imports from FileZilla, WinSCP and PuTTY, and SHA-256 checksums
- Go to a typed path, and optionally reopen the connections you had open last time

<p align="center"><img src="assets/screenshots/transfers.png" alt="Porthmos with local and SFTP file panels and the transfer queue" width="900"></p>

<table>
  <tr>
    <td width="50%"><a href="assets/screenshots/terminal.png"><img src="assets/screenshots/terminal.png" alt="Terminal on the server below the file panels"></a><br><p align="center">Terminal</p></td>
    <td width="50%"><a href="assets/screenshots/server-health.png"><img src="assets/screenshots/server-health.png" alt="Server health overview with a process list"></a><br><p align="center">Server health</p></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/agent-approval.png"><img src="assets/screenshots/agent-approval.png" alt="The agent asking before it runs a command"></a><br><p align="center">Agent: you approve each command</p></td>
    <td width="50%"><a href="assets/screenshots/agent-answer.png"><img src="assets/screenshots/agent-answer.png" alt="The agent answering what is using the disk"></a><br><p align="center">Agent: the answer</p></td>
  </tr>
</table>

See [more screenshots](documentation/general/screenshots.md) and
[all features](documentation/general/features.md).

## Quick install

```sh
curl -fsSL https://github.com/Smyrnis/porthmos/releases/download/gui-preview/install.sh | sh -s -- --preview
```

This installs the preview build of the window app, `porthmos-gui`. There is no
stable release yet. For other ways to install or building from source, see
[Installing and uninstalling](documentation/general/installation.md).

## Documentation

| Page | What it covers |
| --- | --- |
| [Features](documentation/general/features.md) | What Porthmos can do |
| [Screenshots](documentation/general/screenshots.md) | A tour of the window app |
| [Installing and uninstalling](documentation/general/installation.md) | Install scripts, building from source, removal |
| [Keybindings](documentation/general/keybindings.md) | Default keys for every screen |
| [Configuration](documentation/general/configuration.md) | Where settings, connections and state live |
| [Updates and release channels](documentation/general/updates.md) | Background updates and the preview channel |
| [Project layout](documentation/general/project-layout.md) | The Cargo workspace and its crates |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities as described in
[SECURITY.md](SECURITY.md). Everyone taking part follows the
[code of conduct](CODE_OF_CONDUCT.md).

## License

MIT — see [LICENSE](LICENSE).
