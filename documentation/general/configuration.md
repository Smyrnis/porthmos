# Configuration

Settings, saved connections, and bookmarks live under
`$XDG_CONFIG_HOME/porthmos` (or `~/.config/porthmos` if unset) on Linux and
macOS, and under `%APPDATA%\porthmos` on Windows:

- `config.toml` — panel, transfer, edit, terminal, update, search, startup,
  connection, refresh, log viewer, agent, model server, redaction, key-binding
  and theme settings. See
  [`config/config.example.toml`](../../config/config.example.toml) for every
  option with its default.
- `connections.toml` — saved connection profiles.
- `bookmarks.toml` — saved bookmarks.
- `snippets.toml` — saved snippets, as plain text.
- `tunnels.toml` — saved tunnels.
- `known_certificates.toml` — TLS certificates you chose to trust.
- `theme.toml` — optional colours (a base of `system`, `dark`,
  `high-contrast` or `light`, and any colour you want to change). See the end
  of [`config/config.example.toml`](../../config/config.example.toml). Changes
  are read when the app starts.

Transfer history and other state live under `$XDG_STATE_HOME/porthmos`
(or `~/.local/state/porthmos`) on Linux and macOS, and under
`%LOCALAPPDATA%\porthmos` on Windows. That folder holds `state.toml`,
`last_used.toml`, `history.toml`, `unfinished-transfers.toml` (transfers that
were not finished when you quit), `gui-windows.toml` (the window app's window
sizes and positions, and the sizes of the agent and terminal panels), `audit.jsonl` (the audit log, with older files numbered
`.1` to `.5`), `conversations/` (saved agent conversations) and the log.

If you used this app under its old name, TermConnect, your old
`termconnect` config folder is moved to the new location on first start,
unless a `porthmos` folder already exists (Linux and macOS only).

Logs go to `porthmos.log` in that state folder; set `RUST_LOG` to control
verbosity.

## The window

Settings has a page for each of these, and writes them for you. They live in a
`[gui]` table of `config.toml`:

| Key in `[gui]` | Default | What it sets |
| --- | --- | --- |
| `text_size` | 13 | Interface text size, a whole number from 9 to 32. It scales the whole window |
| `row_density` | `"regular"` | Height of file list rows: `"compact"`, `"regular"` or `"roomy"` |
| `date_format` | `"iso"` | How modified times are shown: `"iso"`, `"local"` or `"relative"` |
| `start_folder` | `"last"` | Where the local panel opens: `"last"` (the folder you left), `"home"` or an absolute path |
| `terminal_font` | empty | An installed monospaced font for terminals; empty uses the bundled one |
| `code_font` | empty | The same, for previews, logs and code |

A value that cannot be used is reported as a warning and the default is kept.
Fonts are read when Porthmos starts. `[gui.theme] accent = "#rrggbb"` sets the
accent colour, and `[gui.keys]` rebinds shortcuts (see
[Keybindings](keybindings.md#changing-shortcuts)). The colour theme itself is
chosen in Settings, Appearance, or with `base` in `theme.toml`.

## Terminals

`[terminal] embedded` (default `true`) opens terminals inside the window. Set it
to `false` to use your own terminal program instead.

`[terminal] command` chooses that program, used for "Open external terminal
here" and for editors that run in a terminal. Empty means
`$TERMINAL`, then `x-terminal-emulator`, then a list of common terminals. Write
the program with any arguments (`kitty --single-instance`). Put `{command}`
where the command to run belongs when the program needs it somewhere other
than the end (`wt.exe new-tab {command}`). The setting is also used on macOS
and Windows. The Settings screen has a Terminal row that applies at once.

## What Porthmos remembers

Between runs Porthmos keeps, in the state folder:

- the last folder of each saved connection (`last_used.toml`, next to its
  last-used time). A connection with a start folder set still opens there; the
  remembered folder is used when none is set, and after a lost connection the
  folder you were in is reopened first;
- the last local folder (`state.toml`), where the app opens;
- hidden files and sort order, separately for the local and the remote panel
  (`state.toml`, under `[local_panel]` and `[remote_panel]`). A choice you make
  in the interface wins over `[panel]` in `config.toml` for that panel. To go
  back to the configured values, delete that table from `state.toml`.

- the size and position of the window (`gui-windows.toml`),
  written when the app quits normally, and whether it was maximized (a
  maximized window keeps its normal size for when you restore it). On Wayland
  only the size is restored, because the compositor does not tell the app where
  a window is. Porthmos does not check that a saved position is still on a
  screen; your window manager normally moves a window that would open off screen;
- the transfers that were not finished (`unfinished-transfers.toml`): written
  whenever the set of unfinished transfers changes and every 5 seconds while
  data moves, and read at the next start. A transfer that was running comes
  back stopped and resumes from the saved byte count when you retry it;
- the connections that were open, and which one was active, only when
  `[startup] reopen` is not `"off"` (`state.toml`, keys `reopen` and
  `reopen_active`); see below.

A remembered folder that no longer exists is skipped without a message.

## Reopening connections

`[startup] reopen` in `config.toml` chooses what happens to the saved
connections that were open when you last quit:

- `"off"` (the default) — nothing is remembered and nothing is offered.
- `"ask"` — the empty remote panel shows a button naming them, and the command palette lists "Reopen last
  connections". Nothing connects until you choose it.
- `"auto"` — they are opened one after another when the app starts.

Connections open one at a time, so passwords, key passphrases and host-key
questions come one by one as usual, and a connection that fails does not stop
the ones after it. A connection whose password is saved in the keyring opens
without a prompt, and each one returns to the folder it was last in. Only
saved connections are remembered, in the order you opened them. Changing the
setting in Settings applies at once.

## Proxies

An SFTP or SCP connection keeps its proxy settings in `connections.toml` with
the other options of the connection: `proxy` (`http://host:port`,
`socks5://host:port` or `socks4://host:port`; the port defaults to 8080 for HTTP
and 1080 for SOCKS), `proxy_user`, `proxy_command` and `proxy_jump`. `none` in
`proxy` means no proxy, `none` in `proxy_command` stops the connection from
using the `ProxyCommand` of its `~/.ssh/config` entry, and `none` in
`proxy_jump` stops it from using that entry's `ProxyJump`. The proxy
password is never written to `connections.toml`: it goes to the system keyring
under the connection's name, or is kept until Porthmos quits when there is no
keyring.

A saved connection with no proxy and no jump host of its own uses the
`ProxyCommand` of the `~/.ssh/config` entry that has the same name, host and
port. When a connection has a jump host, that wins over a `ProxyCommand` from
`~/.ssh/config`. Setting `proxy` and `proxy_command` together is an error, and
so is a proxy user or password without a proxy.

A proxy command runs in your shell (`sh -c`, or `cmd /C` on Windows). Porthmos
gives up when the command sends nothing for 30 seconds and shows what it
printed to standard error. A value filled into the command (`%h`, `%r`, and so
on) is refused when it holds anything but letters, digits and a few safe
punctuation marks, or starts with `-`.

The terminal button (`F4` on the remote panel) cannot take a proxy login or a
proxy together with a jump host, so it does not connect then. For an HTTP or
SOCKS proxy without a login it runs `ssh` with `ProxyCommand=nc -X ... -x ...`,
which needs the OpenBSD `nc` (`netcat-openbsd`); on Linux and macOS Porthmos
checks first and says so when `nc` is another version.

## Search limits

`[search] max_depth` (1 to 64, default 16) is how many folder levels below the
starting folder a search reads, and `max_results` (10 to 10000, default 1000) is
how many matches it keeps before it stops and says the list was cut short.
Folders such as `.git` and `node_modules` are searched too.

## Sorting

`[panel] sort_key` is `"name"`, `"size"`, `"modified"` or `"type"` (the file
extension) and `sort_order` is `"ascending"` or `"descending"`. A sort you
choose in the interface is remembered for that panel and wins over the setting.

## Language

The text of the app comes from one language file per language inside
`porthmos-core`. English (`en`) and Greek (`el`) exist today.

`[general] language` is `"auto"` (the default), `"en"` or `"el"`. With `"auto"`
the language comes from the `PORTHMOS_LANG` environment variable, then
`LC_ALL`, then `LANG` (`el_GR.UTF-8` and `el` style values are both
understood); a language that has no file falls back to English. An unknown
value in `config.toml` is reported as a warning and treated as `"auto"`.

Settings > General has a Language section (Automatic, English, Ελληνικά) that
applies at once and writes the setting.

Config and theme warnings, error causes from the operating system and key
names stay in English.

## Agent

The model service and model are chosen in Settings, and kept in `[agent]` as
`provider` (`"anthropic"`, `"openai"`, `"chatgpt"`, `"ollama"`, `"lmstudio"`,
`"llamacpp"` or `"compatible:<name>"`) and `model`. They are the default for new
chats: the model picker in a chat changes that chat only and writes nothing to
`config.toml`. API keys go to the system keyring, never to `config.toml`.

| Key in `[agent]` | Default | What it limits |
| --- | --- | --- |
| `max_turns` | 20 | How many times the model is called for one message |
| `context_limit` | 150000 | The size of the conversation, in tokens |
| `output_budget` | 50000 | The tokens the model may write for one message |
| `run_timeout_secs` | 600 | How long one message may take |
| `tool_result_bytes` | 49152 | How much of one tool result is sent |
| `allow_commands` | `[]` | Commands that run without asking in Auto mode |
| `deny_commands` | `[]` | Commands that are always refused |

In the two lists `*` matches any text, and a pattern ending in ` *` also matches
the command with nothing after it. Commands that only report the state of the machine
(`df`, `uptime`, `ps`, `systemctl status` and the like) already run without
asking in Auto mode, without being listed. A command joined from several
(`a && b`) runs without asking only when every part is listed. A refused command is refused even
when it is also listed as allowed. Treat the refused list as a guard against
mistakes, not as a security boundary: there are many ways to write a command.

A policy is a table `[agent.policies.<name>]` with `mode` (`"read-only"`, `"ask"`,
`"auto"` or `"allow"`, the highest mode the policy allows; `"allow"` when left
out),
`allow_commands` and `deny_commands`. A connection names its policy with
`policy` in `connections.toml`, set in the connection's form. The policy's lists
add to the two in `[agent]`. A policy with a value that cannot be read, or a
connection that names a missing one, means Always ask.

```toml
[agent.policies.careful]
mode = "ask"
deny_commands = ["reboot"]
```

A server of your own is set in `[providers.ollama]`, `[providers.lmstudio]`,
`[providers.llamacpp]` or `[providers.compatible.<name>]` with `address`,
`runs_here` and `context_window`. Plain `http` is accepted for this computer
only. Tick "Models run on this computer" (`runs_here`) only when it is true:
connections marked "Never send to a cloud model" rely on it.

## Files the agent never sends

Porthmos withholds `.env` files, private keys, credential files and most of
`~/.ssh`. Add your own patterns in Settings under Agent > Privacy, or in
`config.toml`; they add to the built-in ones
and never remove from them:

```toml
[redaction]
never_send_paths = ["*.vault", "/etc/myapp/secrets/**"]

[redaction.hosts.prod-web-1]
never_send_paths = ["/srv/customers/**"]
```

A pattern without `/` matches a file name anywhere; one with `/` matches the
whole path. `*` stays inside one folder and `**` crosses folders. These rules
cover the agent's file tools. They do not stop a shell command from reading a
file, so check each command before you approve it.

## Server views and logs

Health, Services and Ports refresh when you press Refresh. Set `auto = true` in
`[refresh.health]`, `[refresh.services]` or `[refresh.ports]` to refresh while
the view is open, every `interval_seconds` (2 to 300). The Live control on the
Overview page sets `[refresh.health]` to off, 2 or 10 seconds.

`[logs] max_lines` (1000 to 200000, default 20000) is how many lines the log
viewer keeps, and `initial_lines` (0 to 5000, default 500) how many it loads
when a log is opened.

## Connection labels

A saved connection keeps `environment` (`"dev"`, `"staging"` or `"prod"`) and
`color` (`"pink"`, `"orange"`, `"yellow"`, `"green"`, `"blue"` or `"purple"`;
`"red"` from older versions shows as pink) in `connections.toml`. Both can be
set in the connection form, also for
`~/.ssh/config` hosts, whose file is not changed.

## Notices

Messages at the bottom of the screen disappear on their own: information after
4 seconds, warnings after 8, errors after 15.
