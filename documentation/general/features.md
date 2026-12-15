# Features

- **File panels** — the local filesystem and the active connection. One panel
  is shown at a time; `Ctrl+\` shows both side by side, and the window
  remembers the choice. Several connections can stay open at once and you
  switch between them with `Ctrl+N` or from the strip on the left. Entries show size, modification time, owner and link targets, and
  the remote panel shows free space.
- **Protocols** — SFTP and SCP (over SSH), FTP and FTPS, WebDAV, and S3 and
  S3-compatible stores (AWS, R2, MinIO, B2). SCP is for SSH servers without
  SFTP. SSH host keys go to `~/.ssh/known_hosts`. A new TLS certificate is
  shown to you and remembered in `known_certificates.toml` once you accept
  it; a certificate that has changed since is refused.
- **Go to a path** — type a folder path instead of clicking through. `~` is
  your home folder, a relative path starts from the folder you are in, and `..`
  goes up. Click the empty part of the path bar, or click a folder in the
  breadcrumbs to jump to it.
- **Saved connections** — host, port, username, identity file, start folder
  and optional password, alongside the hosts read from `~/.ssh/config`.
  Connections can be grouped and tagged, and the list can be filtered. "Test
  connection" tries a connection without opening it, and asks you the same
  question as connecting does when the server's host key is not known yet. Saved
  passwords and secrets go to the system keyring when there is one; without a
  keyring they are kept only until Porthmos quits.
- **Import connections** — bring saved sites in from FileZilla
  (`sitemanager.xml`), WinSCP (`WinSCP.ini`) or PuTTY (its saved sessions, or a
  `.reg` export). You see a table of what was found, tick the rows you want, and
  rows whose name already exists are marked and left alone. Passwords are never
  imported, so you type each one on first connect. A PuTTY or WinSCP session
  that connects through a SOCKS4, SOCKS5 or HTTP proxy comes in with that
  proxy and its user name (not its password, which you type in as well); other
  proxy types are left out and the row says so. Press the Import… button above
  the connection list, or choose "Import connections" in the command palette
  (`Ctrl+P`); Browse… opens a file chooser.
- **Jump hosts** — an SFTP or SCP connection can reach a server that is only
  reachable through one or more bastion hosts. Fill in the connection's "Jump
  host" (`[user@]host[:port]`, comma-separated for several hops, or `none` to
  switch it off), or set `ProxyJump` in `~/.ssh/config`. A saved connection with
  no jump host of its own uses the one of the `~/.ssh/config` entry with the same
  name, host and port. Every hop asks for its host key and password like a normal
  connection, and the terminal button passes the same chain to `ssh -J`.
- **Proxies** — an SFTP or SCP connection can go through an HTTP, SOCKS5 or
  SOCKS4 proxy, or through a command. Fill in the connection's "Proxy"
  (`http://host:port`, `socks5://host:port` or `socks4://host:port`; `none`
  means no proxy), or "Proxy command" (a command that connects its standard
  input and output to the server, such as `ssh -W %h:%p gate`), or set
  `ProxyCommand` in `~/.ssh/config`. A proxy that wants a login uses "Proxy
  user" and "Proxy password"; the password goes to the system keyring like the
  other saved secrets. SOCKS4 has no password. A proxy together with a jump
  host is used for the first connection only (to the first jump host). Setting
  both Proxy and Proxy command is refused. In a proxy command `%h`, `%p`, `%r`,
  `%n`, `%u`, `%%`, `%C`, `%d`, `%i`, `%j`, `%k`, `%L` and `%l` are filled in
  like OpenSSH does; a value that the shell could read as code is refused. The
  terminal button runs `ssh` with the same proxy through `nc` (the OpenBSD
  version, `netcat-openbsd`); it does not connect, instead of going around the
  proxy, when the proxy has a login or is combined with a jump host, or when
  `nc` is the wrong version. See [Proxies](configuration.md#proxies).
- **Reconnect** — off by default. With `[connection] reconnect = true` (also in
  Settings) a dropped connection is retried after 2, 5, 10, 20
  and 40 seconds and the remote panel returns to the folder it was in. It stops
  at once if a password is refused.
- **Background transfers** — copy and move, files or whole folders, queued
  and running in parallel. Transfers can be paused, reordered, cancelled and
  speed-limited. They are written to a `.part` file first. After a cancel or a
  dropped connection, copy the same file again and choose Resume to continue
  where it stopped. Unfinished transfers are saved (every few seconds while data
  moves) and come back after a restart or a crash, stopped and marked "Porthmos
  was closed before this finished"; retry them to continue from the saved byte
  count. A restored move also removes the source folders it emptied. A conflict dialog offers overwrite, skip, rename, resume or cancel,
  for one file or for all of them. Copies between this computer and an SFTP
  or SCP connection keep the file permissions (for example a script stays
  executable); other protocols have no permissions to keep, and a warning says
  so.
- **Folder sync** — compare a local and a remote folder by time or size, one
  way or both ways, review the differences, and run only the ones you tick.
  A one-way sync can also mirror: files and folders that are missing from the
  source are listed as `Delete` rows, none ticked by default, and a confirmation
  names how many files and folders will go. A mirror of an empty source is
  skipped.
  A folder that exists on one side only and is empty is listed as "new empty
  folder" and is created too; a chain of empty folders appears as its innermost
  folder.
- **Edit remote files** — open a remote file in `$VISUAL`, `$EDITOR` or the
  editor set in `config.toml`, and upload it again when you save. A file that
  changed on the server in the meantime is never overwritten silently. The
  question offers "Show differences", which lists what the server's copy and
  yours differ by (files up to `[edit] compare_limit_mib`, 1 MiB by default).
- **Preview** — see the start of a file without downloading it.
- **Properties** — Alt+Enter or the context menu. It measures the size of the chosen files and folders (with a
  progress count you can cancel) and calculates a file's SHA-256 checksum, which
  you can compare with a digest you paste.
- **Permissions** — `P` on SFTP, SCP, FTP and FTPS (when the server accepts
  `SITE CHMOD`) and the local panel. The dialog has read, write and execute
  boxes, boxes for set user ID, set group ID and sticky, and an "Apply to
  everything inside folders" box. Links are not followed. WebDAV and S3 have no modes.
- **Compare folders** — `=` (or "Compare folders" in the palette) marks, in both
  panels, what differs between the two folders shown: only on this side, newer,
  older, a different size, or a file against a folder. It compares names, then
  modification time (2 seconds apart is equal), then size, and does not look
  inside subfolders. Press `=` again to turn it off.
- **Sorting** — by name, size, modification time or type (the file extension),
  ascending or descending. `Ctrl+S` cycles through them, and the column headers
  are clickable.
- **Search** — recursive filename search on either side, and a live filter
  (`/`) for the folder you are in. With `[search] preview` turned on (a
  checkbox in Settings), a pane below the results shows the
  start of the file under the cursor. A search reads up to `[search] max_depth`
  folder levels and keeps `[search] max_results` matches, then says the list
  was cut short. When it could not read some folders it says how many, because
  the results may be missing files. Search shows in the main window: the arrows step through the results and `Enter` shows the one you
  chose in the files. `Ctrl+F` from the same folder brings the list back;
  `Esc` or Close in Search discards it.
- **History** — a log of past transfers.
- **Bookmarks** — jump back to a local or remote folder on a given host.
- **Command palette** — `Ctrl+P` finds actions and hosts to connect or
  disconnect by name. Start the query with `>` to see only actions, `@` for
  only hosts, or `#` to search the files in the open folders.
- **Reopen last connections** — off by default. Turn it on with `[startup]
  reopen` in `config.toml` or in Settings. With
  `"ask"`, the empty remote panel and the command palette offer "Reopen last
  connections"; with `"auto"`, the connections open when the app starts, and
  the tab that was active comes back active. See
  [Configuration](configuration.md#reopening-connections).
- **One window** — a strip of icons on the left switches between Files,
  Connections, Server, Activity and Settings, and a menu beside it lists the
  pages of the one you chose: Saved connections, Tunnels and Keys; Overview,
  Services, Ports, Containers, Logs and Snippets; Transfers and Audit. Under
  the icons are "This computer" and one button for each open connection. The
  terminal opens in a bottom panel (`Ctrl+J`) and the agent in a panel on the
  right (`Ctrl+Shift+A`). Drag the edge of either to resize it; the sizes are
  remembered. The bottom panel and the agent can each be hidden. The window comes
  back at the size and position it had when you last quit, maximized if it was
  (on Wayland, only the size). A new connection makes its remote panel the
  active one. Settings also lets you rebind the shortcuts.
- **Settings** — pages for General (language, startup, updates, refresh, logs),
  Appearance, Files and editing, Terminal, Connections, Shortcuts and Agent. A
  change is saved as soon as you make it: a typed value when you press `Enter`,
  do something else in Settings or leave the page; `Esc` leaves without saving
  it. The address and context size of your own model server are saved with their
  Apply button. `Ctrl+P` can jump straight to a page.
- **Appearance** — a colour theme (system, dark, light or high contrast), an
  accent colour, the interface text size (any whole number from 9 to 32), the
  height of the rows in lists (compact, regular or roomy), how modified times
  are shown (ISO, local or relative), and the fonts of the terminal and of
  code. The folder the local panel starts in (the last one, your home folder or
  a folder you name) is set under General, Startup. Shortcuts that differ from
  their default are marked on the Shortcuts page.
- **Language** — every menu, dialog and message is available in English and
  Greek (Ελληνικά). The language comes from `[general] language` in
  `config.toml`, or from `PORTHMOS_LANG`, `LC_ALL` or `LANG` when that is
  `"auto"`, and anything unknown falls back to English. Settings also has a
  Language choice that applies at once. See
  [Configuration](configuration.md#language).

## Terminal

- **Terminals in the window** — `F4` opens a terminal in the bottom panel: your
  shell in the local folder, or an SSH session in the remote folder of an SFTP
  or SCP connection. Terminals have tabs, can be split right or down, and can be
  searched. `Ctrl+Shift+Space` moves the keyboard between the terminal and the
  rest of the window; see [Keybindings](keybindings.md#terminal).
- **An outside terminal** — "Open external terminal here" (or every `F4` with
  `[terminal] embedded = false`) uses your own terminal program, chosen with
  `[terminal] command`. A saved password is passed to `ssh` automatically when
  `ssh` is OpenSSH 8.4 or newer (or when `sshpass` is installed); otherwise
  `ssh` asks for it.
- **Safer pasting** — a paste with several lines is shown to you first when the
  shell would run it straight away.
- **Input methods** — the terminal accepts text from input methods (IME), used
  to type languages such as Chinese, Japanese or Korean, and accented letters.

## Telling servers apart

Give a connection an **environment** (Development, Staging or Production) and a
**colour** in its form, or as labels for a `~/.ssh/config` host. A terminal on
such a server carries the colour on its tab. It also shows a banner with the
server's name when the server is Production, or when one split holds terminals
of different servers. On a Production server, pasting several lines that can
remove files, damage a disk, turn the server off or lock you out asks first,
even in a shell that would not run them at once. This check covers pasting
only, not what you type.

## Working with servers

These work over SFTP and SCP connections, which can run commands. Monitoring
expects a Linux server. FreeBSD, macOS, OpenBSD, NetBSD and Windows servers are
not supported yet.

- **Overview** — a warning strip when a disk is 90% full or more or a service
  has failed, then cards for CPU, load, memory and network with a graph of the
  last 60 readings each. Below them are the disks, the network interfaces, an
  at-a-glance list that opens Services, Ports, Containers or Tunnels, and the
  process list. Empty mounts, idle interfaces and kernel threads are hidden
  until you ask for them. Select a process to terminate it, force kill it or
  change its priority; `Delete` terminates it. The Live control (Off, 2 s,
  10 s) refreshes the page by itself and is off until you choose it.
- **Services** — filter by All, Running, Stopped or Failed, with counts, in
  groups: failed, running, stopped but starting at boot, stopped and off at
  boot. Select a service to see its details, restart, reload, start or stop it,
  turn it on or off at boot, read its status, open its logs or ask the agent
  about it. `R` restarts and `L` opens the logs. Porthmos works with systemd,
  OpenRC, runit, SysV init and OpenWrt's procd. Without systemd there is no
  journal to follow, with OpenRC enable and disable apply to the `default`
  runlevel, and with runit a service's state can be unknown unless you are
  root. Porthmos uses `sudo` without a password when it is not root; `doas` is
  not supported.
- **Ports** — listening ports grouped as open to the network or this machine
  only, with the usual use of each port number, plus open connections and
  network interfaces. Select a port to check it, open a tunnel to it or copy its
  address. The Checks tab tests a port, pings a host or looks up a name from the
  server, not from your computer.
- **Containers** — Docker containers with live CPU and memory use. Start, stop,
  restart or remove them, read their output, open a shell inside, or browse and
  change their files in a normal file panel. Images, volumes, networks and
  Compose projects are listed under Containers in the side panel: pull an image,
  remove unused images, volumes or networks, bring a project up (also from a
  Compose file on the server) or take it down.
- **Logs** — follow a file or the systemd journal, pause it, and filter by text
  or regular expression.
- **Tunnels** — local, remote and dynamic (SOCKS) port forwarding over a saved
  connection. A tunnel listens on the loopback address only, unless you opt in
  to other addresses. Each row says which connection carries it, and through
  which jump hosts.
- **Snippets** — save commands you run often, in folders and with tags. Write
  `{{name}}` for a value that is asked for each time. Run one on several
  connections at once (eight at a time, each given 60 seconds) and see every
  result, or send a one-line command to a terminal. "Compare output" groups the
  servers that returned the same thing and marks how the others differ from the
  largest group. Snippets can be imported and exported. They are stored as
  plain text, so do not put passwords in them.
- **SSH keys** — generate Ed25519 or RSA keys, import OpenSSH and PuTTY `.ppk`
  keys, install a public key on a server, choose the key a connection uses, and
  view or remove the keys a server accepts.

## Agent

The agent panel (`Ctrl+Shift+A`) lets an AI model look into the server you are
connected to. You choose the model service and bring your own key or account:
Claude, OpenAI, a ChatGPT account, GitHub Copilot, or a server of your own (Ollama, LM Studio,
llama.cpp or any OpenAI-compatible address). Your messages and the results of
its tools are redacted, then sent to that service. Redaction is pattern based,
so it can miss a secret.

### GitHub Copilot

In Settings, under Agent, choose GitHub Copilot and **Sign in with GitHub**. The
first time, Porthmos asks before it downloads GitHub's Copilot program (about
140 MB, under [GitHub's license](https://github.com/github/copilot-cli/blob/main/LICENSE.md)),
checks it against a checksum built into Porthmos, then shows a code to enter on
GitHub. The sign-in is kept in the system keyring.

Your redacted messages and tool results go to GitHub, which passes them to the
model it picks (`auto`) or the one you choose; the panel names the model that
answered. The program can use only Porthmos's tools, under the same approval
rules as every other service. What the program itself reports to GitHub is
covered by GitHub's terms, not by Porthmos.

Each request counts against your Copilot plan. The Free plan has a small monthly
allowance; **Manage usage** shows what is left.

**Sign out** forgets the sign-in, and can also remove the downloaded program. To
withdraw access on GitHub's side, use **Authorized apps**. Uninstalling Porthmos
removes the program.

Its tools are of three kinds:

- **Reading** — server details, metrics, processes, services, ports, network
  interfaces and connections, logs (also following one for up to 15 seconds),
  folders, files (also comparing two), containers and the tunnel list.
- **Commands** — running a shell command; starting, stopping and restarting a
  service; restarting a container or running a command inside it; writing a
  file; and testing a port, pinging a host or looking up a name from the server.
- **Through Porthmos** — copying a file between this computer and the server,
  and creating a tunnel.

Which of these ask you first depends on the mode, which you choose beside the
message box (hover a mode to read what it does):

| Mode | Reading tools | Commands |
| --- | --- | --- |
| Read-only | run | refused |
| Always ask | ask | ask |
| Auto (the default) | run | ask, except read-only commands |
| Allow | run | run |

- **Read-only commands in Auto:** commands that only report the state of the
  machine (`ls`, `df`, `du`, `free`, `uptime`, `ps`, `ss`, `ip addr`,
  `systemctl status`, `docker ps` and the like, alone or piped into `head`,
  `tail`, `wc`, `sort`, `uniq` or `grep`) run without a card. A command that
  reads the contents of a file or a log, writes, uses variables or changes
  anything still asks.

- **Always asked, in every mode:** commands that can remove many files, destroy
  a disk, turn the server off, lock you out or change many things at once, and
  commands Porthmos cannot read in full.
- **Also always asked:** writing a file, copying a file and creating a tunnel.
  A copied file goes through your transfer queue and never replaces one that is
  there; downloads go to your Downloads folder. A file whose name suggests it
  holds secrets is not uploaded. A tunnel it creates is saved with your others,
  where you can stop or delete it, and listens on this computer only.
- **Production servers:** you approve every tool the agent uses, and also every
  result before it is sent to the model. A Production card has a coloured
  heading.
- **The approval card** shows the exact command that will run and whether it
  uses `sudo` or which user runs it. A long script the agent generated is
  described in words, and a file write shows a diff against the current file.
  When the agent says how it will check the result or undo it, that is shown
  too, as the agent's own claim. A card with no answer for 20 minutes is
  refused.
- **Declining** a command can come with a reason, which is sent to the model so
  it follows what you said instead of retrying. Without one the model is told
  to say what it would do instead.
- **Remembering:** on a card you can allow all reads for the rest of this chat,
  which is kept with the chat. For a command, the button is "Always allow this
  command": it adds the command to the list of commands that run without asking
  in Auto mode (Settings, Agent, Rules), where you can remove it again. A command
  with `*` in it can only be allowed for the chat. A command that must always
  ask, and anything on a Production server, ignores it.
- **`sudo` always asks.** On a card for a command that uses `sudo` you
  can type the `sudo` password for that one command. It goes only to Porthmos
  and the server, is never shown to the model, is removed from the output and
  is not stored.
- **Your command lists** — in Settings, list commands that are always refused,
  and commands that run without asking in Auto mode. `*` matches any text. The
  second list never applies to a Production server or to a command from the
  "always asked" group.
- **Policies** — in Settings under Agent, give a policy a name, the highest mode
  it allows and its own two command lists, then choose it for a connection. Your
  general lists still apply. A connection whose policy was removed or cannot be
  read is held to Always ask. Removing a policy asks first.
- **Cloud or local** — mark a connection "Never send to a cloud model" to limit
  it to a model on your own computer.
- **Model per chat** — the model picker beside the message box applies to that
  chat only. The model chosen in Settings is the default for new chats. Models
  that cannot use tools are not offered.
- **The panel** names the server the chat is about, and the model is told which
  server and what day it is. Answers are shown with headings, lists, code and
  bold. A meter shows how much of the model's context the chat has used; when a
  chat outgrows it, the oldest tool results are shortened to make room. A run
  that was cut off has a Continue button, and `Esc` stops a run. A message typed
  while the agent works is queued and sent when it finishes.
- **Ask the agent** — in the command palette: ask about the selection in the
  terminal, about a log, a service, a process, or the file or folder under the
  cursor. The question is put in the message box for you to read and send.
  "Copy the agent conversation" copies the whole chat as text.
- **Conversations** are saved on your computer, 50 per connection. The list can
  be searched by title, and a chat can be renamed, continued or deleted.
  Continuing one sends it to the model again.

The agent's file tools refuse files that commonly hold secrets (`.env`, private
keys, credential files and most of `~/.ssh`). A shell command is not limited by
this, so read a command before you approve it. Add your own patterns in
Settings under Agent > Privacy, for all connections or for one; see
[Configuration](configuration.md#files-the-agent-never-sends).

## Audit log

The Audit view lists, in columns, what the agent did and what you changed on
servers. It can be filtered by connection, by who did it and by result, copied
as text, and by default shows each call once, on the row that says how it
ended; "Show every step" lists the asked and approved rows too. It records
snippet runs, process, service, container and Docker actions, SSH key changes,
and files you upload, edit, rename, delete or change permissions on. What you
type in a terminal is not recorded. Each record is chained to the one before it,
so a change to the log is noticed. The log starts a new file at 10 MB and keeps
the five before it. It stays on your computer.
