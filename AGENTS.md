# Working on bd-ember

The terminal application: windows, tabs, splits and its settings.

Follow the [shared rules](../baby-dragon/AGENTS.md). [HANDOFF.md](HANDOFF.md) says what is true now.

**Start in** [src/app.rs](src/app.rs), [src/layout.rs](src/layout.rs) and [src/config.rs](src/config.rs).

**Rules here**

- Terminal rendering belongs in bd-terminal-view and child processes in bd-pty.
- Commands are literal argv, never shell text.
- Closing asks first while a command runs.

**Focused check** `./scripts/interaction-smoke`
