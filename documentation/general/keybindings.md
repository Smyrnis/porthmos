# Keybindings

The defaults below can be changed in the `[gui.keys]` table of `config.toml`.

The window app has one flat table of shortcuts, not one per screen. Settings,
Connections and Search show inside the main window; `Esc` goes back to the
files. Hover a button to see its key. To go to a typed path, click the empty part of a panel's path bar. The
defaults are below. On macOS `Cmd` stands in for `Ctrl` where the table says
`Cmd/Ctrl`.

| Key | Action |
| --- | --- |
| `↑` `↓` / `k` `j` | Move |
| `PageUp` / `PageDown` / `Home` / `End` | Page up, page down, first entry, last entry |
| `Enter` | Open |
| `Backspace` | Go to the parent folder |
| `Tab` | Switch panel |
| `Space` | Select or deselect |
| `Cmd/Ctrl+A` | Select all |
| `Ctrl+H` | Show or hide hidden files |
| `Ctrl+S` | Change sort order: name, size, modified, type, each ascending then descending |
| `Ctrl+R` | Refresh |
| `/` | Filter files |
| `Esc` | Clear the filter |
| `Ctrl+N` | Next connection tab |
| `Ctrl+\` | Show one file panel or both |
| `F5` | Copy to the other panel |
| `F6` | Move to the other panel |
| `F7` | New folder |
| `F2` | Rename |
| `Shift+P` | Permissions |
| `Alt+Enter` | Properties: size and SHA-256 checksum |
| `Delete` / `F8` | Delete |
| `e` / `F3` | Edit |
| `p` | Preview |
| `F4` | Open a terminal here: your shell on the local panel, `ssh` on the remote panel |
| `Ctrl+T` | Show or hide transfers |
| `Ctrl+J` / `Ctrl+Shift+J` | Show or hide the bottom panel (the terminal) |
| `Ctrl+F` | Search (`Enter` shows the result in the files) |
| `Ctrl+B` / `Ctrl+D` | Bookmarks / bookmark this folder |
| `Ctrl+Y` | Transfer history |
| `Ctrl+U` | Synchronize |
| `=` | Compare the two folders and mark the differences (press again to turn off) |
| `Ctrl+K` / `Ctrl+P` | Command palette (`>` actions only, `@` hosts only, `#` files) |
| `Ctrl+Shift+A` | Show or hide the agent |
| `Ctrl+,` | Settings |
| `Cmd/Ctrl+Q` | Quit |

## Terminal

While the keyboard is in a terminal, keys go to the shell. These are handled by
Porthmos and cannot be changed:

| Key | Action |
| --- | --- |
| `Ctrl+Shift+Space` | Move the keyboard out of the terminal, or back into it |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy the selection / paste |
| `Ctrl+Shift+F` | Search the terminal |
| `Shift+PageUp` / `Shift+PageDown` | Scroll back and forward |
| `Ctrl+Shift+T` | New terminal tab |
| `Ctrl+Shift+PageDown` / `Ctrl+Shift+PageUp` | Next / previous terminal tab |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split right / split down |
| `Ctrl+Shift+arrows` | Move between split panes |
| `Ctrl+Shift+W` | Close the pane |

## Server pages

| Key | Action |
| --- | --- |
| `Up` / `Down` | Move through the services |
| `Enter` | Show the selected service's status, or check the selected port |
| `R` | Restart the selected service |
| `L` | Open the selected service's logs |
| `Delete` | Terminate the selected process on the Overview page |

## Changing shortcuts

"Previous connection tab", "Check for updates", the actions that open a page
(Files, Connections, Overview, Services, Ports, Containers, Logs, Tunnels, Keys,
Snippets, Activity and Audit), the "Ask the agent about…" actions and "Copy the
agent conversation" have no default key; they are in the command palette. In
Settings, Shortcuts, a shortcut that differs from its default is marked.
Shortcuts can be changed in the app's settings or in the `[gui.keys]` table of
`config.toml`, named after the action (`move_up`, `cycle_sort`, `palette`, and
so on). A value is one chord or a list of chords, such as `"Ctrl+G"`. A few
chords are reserved and cannot be assigned: `Alt+F4`, `Alt+Tab`, `F11`, every
`Ctrl+Shift` chord except `Ctrl+Shift+A`, `Ctrl+Shift+B` and `Ctrl+Shift+J`, and the Windows or Super key outside
macOS.
