# Project layout

The repository is a Cargo workspace:

- `porthmos-vfs` — from the `porthmos-vfs` repository by tag; `scripts/link-vfs.sh` links a local checkout. The virtual filesystem contract every protocol
  implements (`FileSystem`, `Protocol`, `Prompter`) and the shared file types.
- `porthmos-lfs` — from the same repository. The local file system as a `FileSystem`.
- `porthmos-ssh` — SSH connections (including hops through `ProxyJump`
  bastion hosts and connections through HTTP, SOCKS or command proxies), host
  keys, `~/.ssh/config` discovery and the `ssh` terminal hand-off, shared by the
  SFTP and SCP protocols. Lives in the `porthmos-access` repository with `porthmos-tunnel` and `porthmos-keys`, used by tag; `scripts/link-access.sh` links a local checkout.
- `porthmos-tls` — certificate trust shared by the FTPS and WebDAV protocols.
- `protocols/` — one crate per remote protocol:
  - `protocols/sftp` (`porthmos-sftp`) — SFTP.
  - `protocols/scp` (`porthmos-scp`) — SCP, for SSH servers without SFTP.
  - `protocols/ftp` (`porthmos-ftp`) — FTP and FTPS.
  - `protocols/webdav` (`porthmos-webdav`) — WebDAV.
  - `protocols/s3` (`porthmos-s3`) — S3-compatible object storage.
- `porthmos-core` — the UI-free engine: connections, listings, transfers,
  sync, folder comparison, editing, search, history, profiles, bookmarks,
  settings and import of connections from other programs, plus the
  translation support (`i18n`, with the language files in
  `porthmos-core/locales`). A frontend drives it by sending commands and
  receiving events. Each protocol
  is a cargo feature, all on by default, as is `keyring`.
- `porthmos-kernel` — the plumbing every feature shares: `Message`, `Severity`,
  `SessionId`, the supervised task registry (`Tasks`, `Scope`) and `Reporter`.
  It depends on no other Porthmos crate and not on `iced`; `porthmos-core`
  re-exports it, and later feature crates will depend on it.
- `porthmos-agent` — the agent loop: turns, limits and the system prompt.
- `porthmos-provider` — the model services the agent can talk to.
- `porthmos-broker` — the tools the agent may use, the permission modes and the
  command checks. Everything the agent does on a server goes through it.
- `porthmos-redact` — removes secrets from text and keeps secret files out. Lives in the `porthmos-common` repository, used by tag.
- `porthmos-audit` — the hash-chained audit log. Also from `porthmos-common`; `scripts/link-common.sh` links a local checkout.
- `porthmos-monitor` — builds the monitoring, service, port, log and Docker
  commands and reads their output. It runs nothing itself.
- `porthmos-term` — the terminal emulator behind the terminals in the window. Lives in the `porthmos-term` repository, used by tag; `scripts/link-term.sh` links a local checkout.
- `porthmos-tunnel` — port forwarding, from `porthmos-access`.
- `porthmos-keys` — SSH key generation, import and `authorized_keys`, from `porthmos-access`.
- `porthmos-highlight` — syntax colouring for file previews.
- `porthmos-ui` — the design tokens of the window: colours, type scale, spacing
  and corner radii, and the bundled IBM Plex fonts. Lives in the `porthmos-ui`
  repository, used by tag; `scripts/link-ui.sh` links a local checkout.
- `porthmos-gui` — the window interface, built as the `porthmos-gui`
  binary. It drives the `porthmos-core` engine.
- `porthmos-update` — the release manifest, signatures and digests shared by
  the release tool and the updater. It and `porthmos-release`, the tool that
  packages, signs and verifies release assets, live in the `porthmos-update`
  repository, used by tag; `scripts/link-update.sh` links a local checkout and
  `scripts/release/porthmos-release.sh` runs the tool from the pinned tag.

Besides the crates:

- `installer/` — the Windows installer script and its build and check scripts.
- `scripts/install`, `scripts/release`, `scripts/icons` — the Linux and macOS
  install and uninstall scripts, the release helpers, and the icon builder.
- `assets/` — the icon and the screenshots used in the documentation.
- `config/` — `config.example.toml`, every setting with its default.
