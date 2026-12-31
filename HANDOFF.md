# bd-ember Handoff

## Verified

- `./scripts/check`: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`,
  unit tests (CLI, versioned config round-trip & sanitization, split-pane tree
  navigation & removal), `--headless-check` (real PTY + `libghostty-vt` round-trip),
  and `desktop-file-validate assets/org.babydragon.ember.desktop`.
- `./scripts/visual-smoke`: real nested Wayland (`kwin_wayland` + `bd-compositor`
  + lavapipe) captures of `main.png`, `splits-tabs.png`, and `settings.png`.
- `bd-files`: wired `Open Terminal Here` in both the folder context menu and
  `More` menu, launching `bd-ember --working-directory <dir>` via literal argv.

## Unverified / Honest Limits

- Visual captures ran on lavapipe software Vulkan (`VK_DRIVER_FILES=.../lvp_icd.json`)
  inside an isolated nested Wayland session; hardware GPU compositing, live
  `tmux`/`vim` interactive sessions, and desktop `xdg-open` execution were not
  exercised in the isolated test environment.
- Background opacity (`background_opacity < 1.0`) is supported in the renderer
  alpha channel, subject to compositor surface translucency support.

## 2026-12-31 · Header and correctness pass

- The header leads with icon actions, then tabs or the path, then window controls.
  Tabs shrink instead of pushing the controls away.
- Open terminals follow live desktop theme changes; find searches the text as
  typed; closing the window asks first while a command runs; configuration saves
  use an exclusive temporary file and absolute XDG paths.
- `./scripts/interaction-smoke` checks the header, live theme and guarded close
  with real pointer input in a private nested session, and captures find.
