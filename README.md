# Ember (`bd-ember`)

Native, GPU-rendered daily-driver terminal emulator for Baby Dragon and Vesper Linux,
built on [`bd-pty`](../bd-pty), [`bd-terminal-view`](../bd-terminal-view),
[`bd-gui`](../bd-gui), and [`bd-theme`](../bd-theme).

![Ember clean default terminal](assets/screenshots/main.png)

*Real isolated terminal capture with synthetic command output; illustrative text, not measured benchmark results.*

## Features

- **Fast VT + GPU rendering**: `libghostty-vt 1.1.0` parsing (384.8 MiB/s) +
  batched GPUI canvas rendering with retained per-row shaped line caching and
  incremental dirty-row updates (2.3 µs/frame single-row, 95.3 µs/frame full
  120×40).
- **Quiet daily-driver UX**: clean single-terminal default with draggable native
  header, inline tabs when >1 tab is open, horizontal and vertical split panes,
  keyboard pane navigation (`Ctrl+Alt+Arrows`), and native Settings (`Ctrl+,`).
- **Search, Selection & Links**: live scrollback find bar (`Ctrl+Shift+F`),
  single/double/triple-click and drag selection, explicit `Ctrl+Shift+C`/`V`
  clipboard (OSC 52 silent clipboard access is blocked), and explicit
  `Ctrl+Click` / context-menu link opening for safe schemes (`http`/`https`/`file`).
- **Shells & Process Safety**: launches your `$SHELL` by default, with optional
  profiles for `fish`, `bash`, `zsh`, and `Weft`, OSC 7 CWD inheritance, and
  confirmation before closing a pane with a live foreground process.
- **Desktop Integration**: `org.babydragon.ember.desktop`, full hicolor icon
  set (`16`–`256` + `scalable`), `--working-directory` / `-e` / `--` CLI, and
  **Open Terminal Here** in `bd-files`.

![Ember tabs and split panes](assets/screenshots/splits-tabs.png)
![Ember native settings](assets/screenshots/settings.png)

## Verification

```bash
./scripts/check
./scripts/visual-smoke
```
