//! Main GPUI window entity for Ember (`bd-ember`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use bd_gui::{
    ButtonVariant, DesktopTheme, Icon, TextField, button_variant, drag_spacer, header_identity,
    header_window_buttons, icon_button, modal_backdrop, modal_card, palette, pill, resize_grips,
    section_label, titlebar_shell, toggle_row,
};
use bd_pty::ShellProfile;
use bd_terminal_view::{SearchState, TerminalEvent, TerminalView, is_safe_external_uri};
use bd_theme::Theme;
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, WindowBounds,
    WindowOptions, div, prelude::FluentBuilder, px, size,
};

use crate::cli::{CliOptions, VisualDemo};
use crate::config::{BellPref, CursorStylePref, EmberConfig, ShellProfilePref};
use crate::layout::{FocusDirection, PaneId, PaneNode, SplitAxis};

struct PaneEntry {
    view: Entity<TerminalView>,
    title: String,
    cwd: Option<PathBuf>,
    _sub: Subscription,
}

struct TabEntry {
    id: u64,
    custom_title: Option<String>,
    root: PaneNode,
    active_pane: PaneId,
}

struct ContextMenuState {
    position: Point<Pixels>,
    pane_id: PaneId,
    link: Option<String>,
    has_selection: bool,
}

enum CloseTarget {
    Pane { id: PaneId, label: String },
    Window { running: usize },
}

/// Top-level Ember terminal window managing tabs, split panes, find bar,
/// context menu, and native settings.
pub struct EmberWindow {
    config: EmberConfig,
    config_path: Option<PathBuf>,
    tabs: Vec<TabEntry>,
    active_tab: usize,
    panes: HashMap<PaneId, PaneEntry>,
    next_id: u64,
    focus_handle: FocusHandle,
    find_open: bool,
    find_field: Option<Entity<TextField>>,
    find_state: SearchState,
    find_query: String,
    _find_sub: Option<Subscription>,
    applied_theme: Theme,
    settings_open: bool,
    context_menu: Option<ContextMenuState>,
    confirm_close: Option<CloseTarget>,
    status_notice: Option<String>,
}

impl Focusable for EmberWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn desktop_to_theme(dt: DesktopTheme) -> Theme {
    match dt {
        DesktopTheme::Dragon => Theme::Dragon,
        DesktopTheme::Dark => Theme::Dark,
        DesktopTheme::Light => Theme::Light,
        DesktopTheme::Vesper => Theme::Vesper,
        DesktopTheme::Obsidian => Theme::Obsidian,
        DesktopTheme::Dawn => Theme::Dawn,
        DesktopTheme::Aurora => Theme::Aurora,
        DesktopTheme::Ember => Theme::Ember,
        DesktopTheme::Matrix => Theme::Matrix,
        DesktopTheme::Ocean => Theme::Ocean,
        DesktopTheme::Forest => Theme::Forest,
        DesktopTheme::Rose => Theme::Rose,
        DesktopTheme::Solar => Theme::Solar,
        DesktopTheme::Arctic => Theme::Arctic,
        DesktopTheme::Midnight => Theme::Midnight,
    }
}

impl EmberWindow {
    /// Create a new Ember window initialized from `cli` and saved user config.
    pub fn new(cli: CliOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config_path = if cli.visual_demo.is_some() {
            None
        } else {
            EmberConfig::default_path()
        };
        let mut config = config_path
            .as_deref()
            .map(EmberConfig::load_from)
            .unwrap_or_default();
        if let Some(prof) = cli.profile {
            config.shell_profile = prof;
        }

        let find_field =
            Some(cx.new(
                |cx| match TextField::new("Find", "Find in terminal…", "", 256, cx) {
                    Ok(f) => f,
                    Err(_) => std::process::abort(),
                },
            ));
        // Typed text reaches the field after its key event, so search when the
        // field itself changes.
        let find_sub = find_field
            .as_ref()
            .map(|field| cx.observe(field, |this, _, cx| this.run_find_query(cx)));
        let focus_handle = cx.focus_handle();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| this.may_close_window(cx))
                .unwrap_or(true)
        });

        let mut this = Self {
            config,
            config_path,
            tabs: Vec::new(),
            active_tab: 0,
            panes: HashMap::new(),
            next_id: 1,
            focus_handle,
            find_open: false,
            find_field,
            find_state: SearchState::default(),
            find_query: String::new(),
            _find_sub: find_sub,
            applied_theme: Self::shared_theme(),
            settings_open: false,
            context_menu: None,
            confirm_close: None,
            status_notice: None,
        };

        if let Some(demo) = cli.visual_demo {
            this.populate_visual_demo(demo, window, cx);
        } else {
            let cwd = cli.working_directory;
            let shell_override = cli.command;
            this.open_new_tab(shell_override, cwd, cli.title, window, cx);
        }

        this
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn shared_theme() -> Theme {
        desktop_to_theme(bd_gui::active_theme())
    }

    fn spawn_pane(
        &mut self,
        shell_override: Option<ShellProfile>,
        cwd: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PaneId> {
        let pane_id = PaneId(self.alloc_id());
        let shared = Self::shared_theme();
        let term_cfg = self
            .config
            .to_terminal_config(shared, shell_override, cwd.clone());
        let view = match TerminalView::spawn_entity(term_cfg, cx) {
            Ok(v) => v,
            Err(err) => {
                self.status_notice = Some(format!("Failed to start terminal: {err}"));
                return None;
            }
        };

        let sub = cx.subscribe_in(
            &view,
            window,
            move |this, _entity, event: &TerminalEvent, window, cx| {
                this.handle_terminal_event(pane_id, event, window, cx);
            },
        );

        let default_title = cwd
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Ember".to_string());

        self.panes.insert(
            pane_id,
            PaneEntry {
                view,
                title: default_title,
                cwd,
                _sub: sub,
            },
        );
        Some(pane_id)
    }

    fn open_new_tab(
        &mut self,
        shell_override: Option<ShellProfile>,
        cwd: Option<PathBuf>,
        custom_title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inherited_cwd = cwd.or_else(|| self.active_pane_cwd());
        let Some(pane_id) = self.spawn_pane(shell_override, inherited_cwd, window, cx) else {
            return;
        };
        let tab_id = self.alloc_id();
        self.tabs.push(TabEntry {
            id: tab_id,
            custom_title,
            root: PaneNode::Leaf(pane_id),
            active_pane: pane_id,
        });
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.focus_pane(pane_id, window, cx);
        cx.notify();
    }

    fn split_active_pane(&mut self, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.active_pane_id() else {
            return;
        };
        let cwd = self.active_pane_cwd();
        let Some(new_id) = self.spawn_pane(None, cwd, window, cx) else {
            return;
        };
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && tab.root.split(target, axis, new_id)
        {
            tab.active_pane = new_id;
            self.focus_pane(new_id, window, cx);
            cx.notify();
        }
    }

    fn active_pane_id(&self) -> Option<PaneId> {
        self.tabs.get(self.active_tab).map(|t| t.active_pane)
    }

    fn active_pane_cwd(&self) -> Option<PathBuf> {
        let id = self.active_pane_id()?;
        self.panes.get(&id).and_then(|p| p.cwd.clone())
    }

    fn focus_pane(&mut self, pane_id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && tab.root.contains(pane_id)
        {
            tab.active_pane = pane_id;
        }
        if let Some(entry) = self.panes.get(&pane_id) {
            let fh = entry.view.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        }
    }

    fn move_pane_focus(
        &mut self,
        dir: FocusDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if let Some(next) = tab.root.neighbor(tab.active_pane, dir) {
            self.focus_pane(next, window, cx);
            cx.notify();
        }
    }

    fn request_close_pane(&mut self, pane_id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.confirm_close_running
            && let Some(entry) = self.panes.get(&pane_id)
        {
            let running = entry
                .view
                .update(cx, |v, _cx| !v.has_exited() && v.has_foreground_process());
            if running {
                self.confirm_close = Some(CloseTarget::Pane {
                    id: pane_id,
                    label: entry.title.clone(),
                });
                cx.notify();
                return;
            }
        }
        self.force_close_pane(pane_id, window, cx);
    }

    /// Whether the whole window may close now. Asks first when the user wants
    /// confirmation and any tab still has a foreground command.
    fn may_close_window(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.config.confirm_close_running {
            return true;
        }
        let running = self
            .panes
            .values()
            .filter(|entry| {
                entry
                    .view
                    .update(cx, |v, _| !v.has_exited() && v.has_foreground_process())
            })
            .count();
        if running == 0 {
            return true;
        }
        self.confirm_close = Some(CloseTarget::Window { running });
        cx.notify();
        false
    }

    fn force_close_pane(&mut self, pane_id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close = None;
        self.context_menu = None;
        if let Some(entry) = self.panes.remove(&pane_id) {
            entry.view.update(cx, |v, _cx| v.terminate());
        }

        let mut remove_tab_idx: Option<usize> = None;
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            if !tab.root.contains(pane_id) {
                continue;
            }
            let taken = std::mem::replace(&mut tab.root, PaneNode::Leaf(PaneId(0)));
            match taken.remove(pane_id) {
                Some(new_root) => {
                    if tab.active_pane == pane_id {
                        tab.active_pane = new_root.first_leaf();
                    }
                    tab.root = new_root;
                }
                None => {
                    remove_tab_idx = Some(idx);
                }
            }
            break;
        }

        if let Some(idx) = remove_tab_idx {
            self.tabs.remove(idx);
            if self.tabs.is_empty() {
                window.remove_window();
                return;
            }
            self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
        }

        if let Some(active) = self.active_pane_id() {
            self.focus_pane(active, window, cx);
        }
        cx.notify();
    }

    fn switch_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.tabs.len() {
            self.active_tab = idx;
            if let Some(pane) = self.active_pane_id() {
                self.focus_pane(pane, window, cx);
            }
            cx.notify();
        }
    }

    fn reorder_active_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 {
            return;
        }
        let target =
            (self.active_tab as isize + delta).clamp(0, (self.tabs.len() - 1) as isize) as usize;
        if target != self.active_tab {
            self.tabs.swap(self.active_tab, target);
            self.active_tab = target;
            cx.notify();
        }
    }

    fn handle_terminal_event(
        &mut self,
        pane_id: PaneId,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalEvent::TitleChanged(title) => {
                if let Some(p) = self.panes.get_mut(&pane_id) {
                    p.title = title.clone();
                }
                cx.notify();
            }
            TerminalEvent::CwdChanged(cwd) => {
                if let Some(p) = self.panes.get_mut(&pane_id) {
                    p.cwd = Some(cwd.clone());
                }
                cx.notify();
            }
            TerminalEvent::Bell => {
                cx.notify();
            }
            TerminalEvent::Exited(_) => {
                self.force_close_pane(pane_id, window, cx);
            }
            TerminalEvent::OpenLink(url) => {
                self.open_external_link(url);
            }
            TerminalEvent::ContextMenuRequested {
                position,
                link,
                has_selection,
            } => {
                self.context_menu = Some(ContextMenuState {
                    position: *position,
                    pane_id,
                    link: link.clone(),
                    has_selection: *has_selection,
                });
                cx.notify();
            }
            TerminalEvent::SearchUpdated(state) => {
                self.find_state = state.clone();
                cx.notify();
            }
        }
    }

    fn open_external_link(&mut self, url: &str) {
        if !is_safe_external_uri(url) {
            self.status_notice = Some("Blocked unsafe link scheme".to_string());
            return;
        }
        let _ = Command::new("xdg-open").arg(url).spawn();
    }

    fn apply_config_to_all_panes(&mut self, cx: &mut Context<Self>) {
        self.config = self.config.clone().sanitized();
        if let Some(path) = &self.config_path {
            let _ = self.config.save_to(path);
        }
        self.restyle_panes(cx);
    }

    fn restyle_panes(&mut self, cx: &mut Context<Self>) {
        self.applied_theme = Self::shared_theme();
        let term_cfg = self
            .config
            .to_terminal_config(self.applied_theme, None, None);
        for pane in self.panes.values() {
            pane.view
                .update(cx, |v, cx| v.apply_settings(&term_cfg, cx));
        }
        cx.notify();
    }

    fn run_find_query(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.find_field else {
            return;
        };
        let query = field.read(cx).text().to_string();
        // The field also reports caret and focus changes; keep the current match.
        if !self.find_open || query == self.find_query {
            return;
        }
        self.find_query.clone_from(&query);
        if let Some(id) = self.active_pane_id()
            && let Some(pane) = self.panes.get(&id)
        {
            self.find_state = pane.view.update(cx, |v, cx| v.set_search_query(&query, cx));
        }
        cx.notify();
    }

    fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open {
            self.close_find(window, cx);
            return;
        }
        self.find_open = true;
        if let Some(field) = &self.find_field {
            let fh = field.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        }
        self.run_find_query(cx);
        cx.notify();
    }

    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        if !self.settings_open
            && let Some(id) = self.active_pane_id()
        {
            self.focus_pane(id, window, cx);
        }
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_query.clear();
        self.find_state = SearchState::default();
        if let Some(id) = self.active_pane_id()
            && let Some(pane) = self.panes.get(&id)
        {
            pane.view.update(cx, |v, cx| v.clear_search(cx));
            self.focus_pane(id, window, cx);
        }
        cx.notify();
    }

    fn spawn_new_window(&self, cx: &mut Context<Self>) {
        let cwd = self.active_pane_cwd();
        let cli = CliOptions {
            working_directory: cwd,
            ..CliOptions::default()
        };
        let opts = ember_window_options(cx);
        let opened = cx.open_window(opts, move |window, cx| {
            window.set_window_title("Ember");
            cx.new(|cx| EmberWindow::new(cli, window, cx))
        });
        cx.spawn(async move |_, cx| {
            let _ = opened.await;
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        if ks.key == "escape" {
            if self.context_menu.is_some() {
                self.context_menu = None;
                cx.notify();
                return;
            }
            if self.confirm_close.is_some() {
                self.confirm_close = None;
                cx.notify();
                return;
            }
            if self.settings_open {
                self.toggle_settings(window, cx);
                return;
            }
            if self.find_open {
                self.close_find(window, cx);
                return;
            }
        }

        if self.find_open
            && let Some(field) = &self.find_field
            && field.read(cx).focus_handle(cx).is_focused(window)
        {
            if ks.key == "enter" {
                if let Some(id) = self.active_pane_id()
                    && let Some(pane) = self.panes.get(&id)
                {
                    self.find_state = pane.view.update(cx, |v, cx| {
                        if shift {
                            v.search_prev(cx)
                        } else {
                            v.search_next(cx)
                        }
                    });
                }
                cx.notify();
                return;
            }
            // Plain typing belongs to the field; window shortcuts still work.
            if !ctrl {
                return;
            }
        }

        if ctrl && shift && !alt {
            match ks.key.as_str() {
                "t" | "T" => {
                    self.open_new_tab(None, None, None, window, cx);
                    return;
                }
                "n" | "N" => {
                    self.spawn_new_window(cx);
                    return;
                }
                "d" | "D" => {
                    self.split_active_pane(SplitAxis::Horizontal, window, cx);
                    return;
                }
                "e" | "E" => {
                    self.split_active_pane(SplitAxis::Vertical, window, cx);
                    return;
                }
                "w" | "W" => {
                    if let Some(id) = self.active_pane_id() {
                        self.request_close_pane(id, window, cx);
                    }
                    return;
                }
                "f" | "F" => {
                    self.toggle_find(window, cx);
                    return;
                }
                "tab" => {
                    if !self.tabs.is_empty() {
                        let prev = if self.active_tab == 0 {
                            self.tabs.len() - 1
                        } else {
                            self.active_tab - 1
                        };
                        self.switch_tab(prev, window, cx);
                    }
                    return;
                }
                "pageup" => {
                    self.reorder_active_tab(-1, cx);
                    return;
                }
                "pagedown" => {
                    self.reorder_active_tab(1, cx);
                    return;
                }
                _ => {}
            }
        }

        if ctrl && alt {
            let dir = match ks.key.as_str() {
                "left" => Some(FocusDirection::Left),
                "right" => Some(FocusDirection::Right),
                "up" => Some(FocusDirection::Up),
                "down" => Some(FocusDirection::Down),
                _ => None,
            };
            if let Some(d) = dir {
                self.move_pane_focus(d, window, cx);
                return;
            }
        }

        if ctrl && !shift && !alt {
            match ks.key.as_str() {
                "," => {
                    self.toggle_settings(window, cx);
                }
                "tab" => {
                    if !self.tabs.is_empty() {
                        let next = (self.active_tab + 1) % self.tabs.len();
                        self.switch_tab(next, window, cx);
                    }
                }
                "+" | "=" => {
                    self.config.font_size = (self.config.font_size + 1.0).clamp(8.0, 40.0);
                    self.apply_config_to_all_panes(cx);
                }
                "-" => {
                    self.config.font_size = (self.config.font_size - 1.0).clamp(8.0, 40.0);
                    self.apply_config_to_all_panes(cx);
                }
                "0" => {
                    self.config.font_size = 13.5;
                    self.apply_config_to_all_panes(cx);
                }
                _ => {}
            }
        }
    }

    fn populate_visual_demo(
        &mut self,
        demo: VisualDemo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let demo_shell = |script: &str| ShellProfile::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        };

        match demo {
            VisualDemo::Main => {
                let script = concat!(
                    "printf '\\033]2;ember — ~/workspace/vesper\\007'; ",
                    "printf '\\033[1;38;2;200;168;255mvesper@ember\\033[0m:\\033[38;2;123;166;240m~/workspace/vesper\\033[0m$ git status -sb\\r\\n'; ",
                    "printf '\\033[38;2;142;204;143m## main...origin/main\\033[0m\\r\\n'; ",
                    "printf ' M bd-terminal-view/src/render.rs\\r\\n'; ",
                    "printf ' M bd-ember/src/app.rs\\r\\n\\r\\n'; ",
                    "printf '\\033[1;38;2;200;168;255mvesper@ember\\033[0m:\\033[38;2;123;166;240m~/workspace/vesper\\033[0m$ cargo run --release --example bench\\r\\n'; ",
                    "printf '\\033[38;2;240;156;72mEmber VT Benchmark (libghostty-vt 1.1.0, 120x40)\\033[0m\\r\\n'; ",
                    "printf '  ANSI truecolor VT parse:   \\033[1;32m384.8 MiB/s\\033[0m\\r\\n'; ",
                    "printf '  Unicode/CJK/Emoji parse:   \\033[1;32m316.8 MiB/s\\033[0m  (世界 e\\xcc\\x81 🔥)\\r\\n'; ",
                    "printf '  Full-screen snapshot:       \\033[1;36m95.3 us/frame\\033[0m\\r\\n'; ",
                    "printf '  Single-row dirty update:     \\033[1;36m2.3 us/frame\\033[0m\\r\\n\\r\\n'; ",
                    "printf '\\033[1;38;2;200;168;255mvesper@ember\\033[0m:\\033[38;2;123;166;240m~/workspace/vesper\\033[0m$ '; ",
                    "sleep 60"
                );
                self.open_new_tab(
                    Some(demo_shell(script)),
                    Some(PathBuf::from("/tmp")),
                    Some("~/workspace/vesper".to_string()),
                    window,
                    cx,
                );
            }
            VisualDemo::Splits => {
                let left = concat!(
                    "printf '\\033]2;build — bd-ember\\007'; ",
                    "printf '\\033[1;35m$ cargo test --workspace\\033[0m\\r\\n'; ",
                    "printf '   Compiling bd-pty v0.5.0-dev\\r\\n'; ",
                    "printf '   Compiling ghostty-vt-ffi v0.1.0\\r\\n'; ",
                    "printf '   Compiling bd-terminal-view v0.1.0\\r\\n'; ",
                    "printf '   Compiling bd-ember v0.1.0\\r\\n'; ",
                    "printf '\\033[32mtest result: ok. 14 passed; 0 failed\\033[0m\\r\\n\\r\\n'; ",
                    "printf '\\033[1;35m$ \\033[0m'; sleep 60"
                );
                let top_right = concat!(
                    "printf '\\033]2;logs — wayland\\007'; ",
                    "printf '\\033[36m[INFO]\\033[0m libghostty-vt 1.1.0 initialized\\r\\n'; ",
                    "printf '\\033[36m[INFO]\\033[0m GPUI surface 1280x800\\r\\n'; ",
                    "printf '\\033[32m[OK]\\033[0m   OSC 7 cwd tracking active\\r\\n'; ",
                    "printf '\\033[33m[SEC]\\033[0m  OSC 52 silent clipboard blocked\\r\\n'; ",
                    "sleep 60"
                );
                let bot_right = concat!(
                    "printf '\\033]2;palette — ansi\\007'; ",
                    "printf '\\033[1mVesper Dusk ANSI 16\\033[0m\\r\\n'; ",
                    "printf '\\033[40m   \\033[41m   \\033[42m   \\033[43m   \\033[44m   \\033[45m   \\033[46m   \\033[47m   \\033[0m\\r\\n'; ",
                    "printf '\\033[100m   \\033[101m   \\033[102m   \\033[103m   \\033[104m   \\033[105m   \\033[106m   \\033[107m   \\033[0m\\r\\n'; ",
                    "printf 'Unicode: こんにちは • café • 🚀\\r\\n'; sleep 60"
                );
                self.open_new_tab(
                    Some(demo_shell(left)),
                    Some(PathBuf::from("/tmp")),
                    Some("dev-workspace".to_string()),
                    window,
                    cx,
                );
                let p1 = self.tabs.first().map(|t| t.active_pane);
                let p2 = self.spawn_pane(Some(demo_shell(top_right)), None, window, cx);
                let p3 = self.spawn_pane(Some(demo_shell(bot_right)), None, window, cx);
                if let (Some(p1), Some(p2), Some(p3)) = (p1, p2, p3)
                    && let Some(tab) = self.tabs.get_mut(0)
                {
                    tab.root.split(p1, SplitAxis::Horizontal, p2);
                    tab.root.split(p2, SplitAxis::Vertical, p3);
                    tab.active_pane = p1;
                }
                self.open_new_tab(
                    Some(demo_shell("printf 'Secondary tab ready\\r\\n'; sleep 60")),
                    Some(PathBuf::from("/tmp")),
                    Some("docs".to_string()),
                    window,
                    cx,
                );
                self.active_tab = 0;
                if let Some(id) = self.active_pane_id() {
                    self.focus_pane(id, window, cx);
                }
            }
            VisualDemo::Settings => {
                let script = concat!(
                    "printf '\\033]2;ember — settings\\007'; ",
                    "printf '\\033[1;38;2;200;168;255mvesper@ember\\033[0m$ echo \"Ember native settings\"\\r\\n'; ",
                    "printf 'Ember native settings\\r\\n'; sleep 60"
                );
                self.open_new_tab(
                    Some(demo_shell(script)),
                    Some(PathBuf::from("/tmp")),
                    Some("ember".to_string()),
                    window,
                    cx,
                );
                self.settings_open = true;
            }
        }
    }

    fn tab_title(&self, tab: &TabEntry) -> String {
        if let Some(custom) = &tab.custom_title {
            return custom.clone();
        }
        self.panes
            .get(&tab.active_pane)
            .map(|p| p.title.clone())
            .unwrap_or_else(|| "Ember".to_string())
    }

    fn render_pane_node(
        &self,
        node: &PaneNode,
        active_pane: PaneId,
        multi_pane: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let p = palette();
        match node {
            PaneNode::Leaf(id) => {
                let is_active = *id == active_pane;
                let border_color = if multi_pane {
                    if is_active { p.accent } else { p.border }
                } else {
                    gpui::Hsla::transparent_black()
                };
                let pane_view = self
                    .panes
                    .get(id)
                    .map(|entry| entry.view.clone().into_any_element())
                    .unwrap_or_else(|| div().into_any_element());
                let pane_title = self
                    .panes
                    .get(id)
                    .map(|e| e.title.clone())
                    .unwrap_or_else(|| "Ember".to_string());
                let pid = *id;
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .border_1()
                    .border_color(border_color)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            this.focus_pane(pid, window, cx);
                            cx.notify();
                        }),
                    )
                    .when(multi_pane, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .h(px(22.0))
                                .px(px(8.0))
                                .bg(p.panel)
                                .border_b_1()
                                .border_color(p.border)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if is_active { p.body } else { p.muted })
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis_start()
                                        .child(pane_title),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("pane-close-{}", pid.0)))
                                        .px(px(4.0))
                                        .text_xs()
                                        .text_color(p.muted)
                                        .hover(|s| s.text_color(p.body))
                                        .cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.request_close_pane(pid, window, cx);
                                        }))
                                        .child("×"),
                                ),
                        )
                    })
                    .child(div().flex_1().min_h_0().size_full().child(pane_view))
                    .into_any_element()
            }
            PaneNode::Split {
                axis,
                first,
                second,
                ..
            } => {
                let container = match axis {
                    SplitAxis::Horizontal => div().flex().flex_row().gap(px(2.0)),
                    SplitAxis::Vertical => div().flex().flex_col().gap(px(2.0)),
                };
                container
                    .flex_1()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(self.render_pane_node(first, active_pane, multi_pane, cx))
                    .child(self.render_pane_node(second, active_pane, multi_pane, cx))
                    .into_any_element()
            }
        }
    }

    fn render_header(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let client = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );
        let multi_tab = self.tabs.len() > 1;
        let single_title = self
            .tabs
            .get(self.active_tab)
            .map(|t| self.tab_title(t))
            .unwrap_or_else(|| "Ember".to_string());

        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .child(
                icon_button("ember-new-tab", Icon::Plus, "New Tab (Ctrl+Shift+T)", false).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.open_new_tab(None, None, None, window, cx);
                    }),
                ),
            )
            .child(
                icon_button(
                    "ember-split-h",
                    Icon::SplitRight,
                    "Split Right (Ctrl+Shift+D)",
                    false,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.split_active_pane(SplitAxis::Horizontal, window, cx);
                })),
            )
            .child(
                icon_button(
                    "ember-split-v",
                    Icon::SplitDown,
                    "Split Down (Ctrl+Shift+E)",
                    false,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.split_active_pane(SplitAxis::Vertical, window, cx);
                })),
            )
            .child(
                icon_button(
                    "ember-find",
                    Icon::Search,
                    "Find (Ctrl+Shift+F)",
                    self.find_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_find(window, cx))),
            )
            .child(
                icon_button(
                    "ember-settings",
                    Icon::Settings,
                    "Settings (Ctrl+,)",
                    self.settings_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_settings(window, cx))),
            );

        titlebar_shell()
            .child(actions)
            .map(|bar| {
                if multi_tab {
                    bar.child(self.render_tabs(cx))
                        .child(drag_spacer(client).min_w(px(64.0)))
                } else {
                    bar.child(header_identity(single_title, client))
                }
            })
            .child(header_window_buttons(
                window,
                cx.listener(|this, _, window, cx| {
                    if this.may_close_window(cx) {
                        window.remove_window();
                    }
                }),
            ))
    }

    /// Tabs shrink together so they never push the window controls away.
    fn render_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = palette();
        let mut tabs = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(4.0))
            .min_w_0()
            .overflow_hidden();
        for (idx, tab) in self.tabs.iter().enumerate() {
            let active = idx == self.active_tab;
            let close_pane = tab.active_pane;
            tabs = tabs.child(
                div()
                    .id(SharedString::from(format!("ember-tab-{}", tab.id)))
                    .flex()
                    .items_center()
                    .min_w(px(44.0))
                    .max_w(px(220.0))
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(if active { p.raised } else { p.panel })
                    .border_1()
                    .border_color(if active { p.accent } else { p.border })
                    .text_xs()
                    .text_color(if active { p.body } else { p.muted })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(idx, window, cx);
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .child(self.tab_title(tab)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("ember-tab-close-{}", tab.id)))
                            .flex_none()
                            .px(px(3.0))
                            .text_xs()
                            .text_color(p.muted)
                            .hover(|s| s.text_color(p.body))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request_close_pane(close_pane, window, cx);
                            }))
                            .child("×"),
                    ),
            );
        }
        tabs
    }

    fn render_find_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = palette();
        let match_label = if self.find_state.total_matches == 0 {
            "0 matches".to_string()
        } else {
            let idx = self.find_state.selected_index.map_or(0, |i| i + 1);
            format!("{idx} / {}", self.find_state.total_matches)
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(6.0))
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border)
            .when_some(self.find_field.clone(), |el, field| {
                el.child(div().w(px(260.0)).child(field))
            })
            .child(div().text_xs().text_color(p.muted).child(match_label))
            .child(
                button_variant("find-prev", "Prev", ButtonVariant::Secondary).on_click(
                    cx.listener(|this, _, _window, cx| {
                        if let Some(id) = this.active_pane_id()
                            && let Some(pane) = this.panes.get(&id)
                        {
                            this.find_state = pane.view.update(cx, |v, cx| v.search_prev(cx));
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                button_variant("find-next", "Next", ButtonVariant::Secondary).on_click(
                    cx.listener(|this, _, _window, cx| {
                        if let Some(id) = this.active_pane_id()
                            && let Some(pane) = this.panes.get(&id)
                        {
                            this.find_state = pane.view.update(cx, |v, cx| v.search_next(cx));
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                button_variant("find-close", "Close", ButtonVariant::Ghost).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_find(window, cx);
                    },
                )),
            )
    }

    fn render_context_menu(
        &self,
        menu: &ContextMenuState,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = palette();
        let pid = menu.pane_id;
        let vp = window.viewport_size();
        let vp_w: f32 = vp.width.into();
        let vp_h: f32 = vp.height.into();
        let menu_w = 200.0_f32;
        let menu_h = 250.0_f32;
        let x: f32 = menu.position.x.into();
        let y: f32 = menu.position.y.into();
        let clamped_x = x.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0));
        let clamped_y = y.clamp(38.0, (vp_h - menu_h - 8.0).max(38.0));

        let item = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(5.0))
                .text_xs()
                .text_color(p.body)
                .hover(|s| s.bg(p.hover))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(label)
        };

        let mut box_el = div()
            .absolute()
            .left(px(clamped_x))
            .top(px(clamped_y))
            .w(px(menu_w))
            .p(px(5.0))
            .rounded(px(8.0))
            .bg(p.raised)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap(px(2.0));

        if menu.has_selection {
            box_el = box_el.child(
                item("ctx-copy", "Copy (Ctrl+Shift+C)").on_click(cx.listener(
                    move |this, _, _window, cx| {
                        if let Some(pane) = this.panes.get(&pid) {
                            pane.view.update(cx, |v, cx| {
                                v.copy_selection(cx);
                            });
                        }
                        this.context_menu = None;
                        cx.notify();
                    },
                )),
            );
        }

        box_el = box_el.child(
            item("ctx-paste", "Paste (Ctrl+Shift+V)").on_click(cx.listener(
                move |this, _, _window, cx| {
                    if let Some(pane) = this.panes.get(&pid) {
                        pane.view.update(cx, |v, cx| v.paste_from_clipboard(cx));
                    }
                    this.context_menu = None;
                    cx.notify();
                },
            )),
        );

        if let Some(url) = menu.link.clone() {
            box_el = box_el.child(item("ctx-open-link", "Open Link").on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.open_external_link(&url);
                    this.context_menu = None;
                    cx.notify();
                },
            )));
        }

        box_el
            .child(item("ctx-split-h", "Split Right").on_click(cx.listener(
                |this, _, window, cx| {
                    this.context_menu = None;
                    this.split_active_pane(SplitAxis::Horizontal, window, cx);
                },
            )))
            .child(item("ctx-split-v", "Split Down").on_click(cx.listener(
                |this, _, window, cx| {
                    this.context_menu = None;
                    this.split_active_pane(SplitAxis::Vertical, window, cx);
                },
            )))
            .child(item("ctx-reset", "Clear & Reset").on_click(cx.listener(
                move |this, _, _window, cx| {
                    if let Some(pane) = this.panes.get(&pid) {
                        pane.view.update(cx, |v, cx| v.reset_terminal(cx));
                    }
                    this.context_menu = None;
                    cx.notify();
                },
            )))
            .child(item("ctx-settings", "Settings…").on_click(cx.listener(
                |this, _, _window, cx| {
                    this.context_menu = None;
                    this.settings_open = true;
                    cx.notify();
                },
            )))
            .child(item("ctx-close", "Close Pane").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.context_menu = None;
                    this.request_close_pane(pid, window, cx);
                },
            )))
    }

    fn render_settings_modal(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = palette();
        let themes: [(Option<Theme>, &'static str, &'static str); 9] = [
            (None, "set-theme-desktop", "Desktop"),
            (Some(Theme::Dragon), "set-theme-dragon", "Dragon"),
            (Some(Theme::Dark), "set-theme-dark", "Dark"),
            (Some(Theme::Light), "set-theme-light", "Light"),
            (Some(Theme::Vesper), "set-theme-vesper", "Vesper"),
            (Some(Theme::Ember), "set-theme-ember", "Ember"),
            (Some(Theme::Aurora), "set-theme-aurora", "Aurora"),
            (Some(Theme::Dawn), "set-theme-dawn", "Dawn"),
            (Some(Theme::Midnight), "set-theme-midnight", "Midnight"),
        ];
        let fonts: [(&'static str, &'static str); 4] = [
            ("set-font-jb", "JetBrains Mono"),
            ("set-font-fira", "Fira Code"),
            ("set-font-dejavu", "DejaVu Sans Mono"),
            ("set-font-mono", "monospace"),
        ];
        let scrollbacks: [(&'static str, usize, &'static str); 4] = [
            ("set-sb-2k", 2_000, "2,000"),
            ("set-sb-10k", 10_000, "10,000"),
            ("set-sb-25k", 25_000, "25,000"),
            ("set-sb-50k", 50_000, "50,000"),
        ];

        let mut theme_row = div().flex().flex_wrap().gap(px(6.0));
        for (opt, id, label) in themes {
            let active = self.config.theme_override == opt;
            theme_row = theme_row.child(pill(id, label, active).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.config.theme_override = opt;
                    this.apply_config_to_all_panes(cx);
                },
            )));
        }

        let mut font_row = div().flex().flex_wrap().gap(px(6.0));
        for (id, fam) in fonts {
            let active = self.config.font_family == fam;
            font_row = font_row.child(pill(id, fam, active).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.config.font_family = fam.to_string();
                    this.apply_config_to_all_panes(cx);
                },
            )));
        }

        let cursor_row = div()
            .flex()
            .gap(px(6.0))
            .child(
                pill(
                    "set-cur-block",
                    "Block",
                    self.config.cursor_shape == CursorStylePref::Block,
                )
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.config.cursor_shape = CursorStylePref::Block;
                    this.apply_config_to_all_panes(cx);
                })),
            )
            .child(
                pill(
                    "set-cur-bar",
                    "Bar",
                    self.config.cursor_shape == CursorStylePref::Bar,
                )
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.config.cursor_shape = CursorStylePref::Bar;
                    this.apply_config_to_all_panes(cx);
                })),
            )
            .child(
                pill(
                    "set-cur-under",
                    "Underline",
                    self.config.cursor_shape == CursorStylePref::Underline,
                )
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.config.cursor_shape = CursorStylePref::Underline;
                    this.apply_config_to_all_panes(cx);
                })),
            );

        let shell_defs: [(&'static str, ShellProfilePref); 5] = [
            ("set-sh-def", ShellProfilePref::Default),
            ("set-sh-fish", ShellProfilePref::Fish),
            ("set-sh-bash", ShellProfilePref::Bash),
            ("set-sh-zsh", ShellProfilePref::Zsh),
            ("set-sh-weft", ShellProfilePref::Weft),
        ];
        let mut shell_row = div().flex().flex_wrap().gap(px(6.0));
        for (id, prof) in shell_defs {
            let active = self.config.shell_profile == prof;
            shell_row = shell_row.child(pill(id, prof.label(), active).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.config.shell_profile = prof;
                    this.apply_config_to_all_panes(cx);
                },
            )));
        }

        let mut sb_row = div().flex().gap(px(6.0));
        for (id, lines, label) in scrollbacks {
            let active = self.config.scrollback_lines == lines;
            sb_row = sb_row.child(pill(id, label, active).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.config.scrollback_lines = lines;
                    this.apply_config_to_all_panes(cx);
                },
            )));
        }

        modal_backdrop().child(
            modal_card("Ember Settings", 560.0)
                .child(section_label("THEME"))
                .child(theme_row)
                .child(section_label("FONT"))
                .child(font_row)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .child(format!("Size: {:.1} pt", self.config.font_size)),
                        )
                        .child(
                            button_variant("font-dec", "−", ButtonVariant::Secondary).on_click(
                                cx.listener(|this, _, _window, cx| {
                                    this.config.font_size =
                                        (this.config.font_size - 1.0).clamp(8.0, 40.0);
                                    this.apply_config_to_all_panes(cx);
                                }),
                            ),
                        )
                        .child(
                            button_variant("font-inc", "+", ButtonVariant::Secondary).on_click(
                                cx.listener(|this, _, _window, cx| {
                                    this.config.font_size =
                                        (this.config.font_size + 1.0).clamp(8.0, 40.0);
                                    this.apply_config_to_all_panes(cx);
                                }),
                            ),
                        ),
                )
                .child(section_label("CURSOR & BELL"))
                .child(cursor_row)
                .child(
                    toggle_row("set-blink", "Blink cursor", self.config.cursor_blink).on_click(
                        cx.listener(|this, _, _window, cx| {
                            this.config.cursor_blink = !this.config.cursor_blink;
                            this.apply_config_to_all_panes(cx);
                        }),
                    ),
                )
                .child(
                    toggle_row(
                        "set-bell",
                        "Visual bell flash",
                        self.config.bell == BellPref::Visual,
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.config.bell = if this.config.bell == BellPref::Visual {
                            BellPref::Off
                        } else {
                            BellPref::Visual
                        };
                        this.apply_config_to_all_panes(cx);
                    })),
                )
                .child(section_label("SHELL & HISTORY"))
                .child(shell_row)
                .child(sb_row)
                .child(
                    toggle_row(
                        "set-confirm-close",
                        "Confirm closing pane with running foreground command",
                        self.config.confirm_close_running,
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.config.confirm_close_running = !this.config.confirm_close_running;
                        this.apply_config_to_all_panes(cx);
                    })),
                )
                .child(div().flex().justify_end().child(
                    button_variant("settings-done", "Done", ButtonVariant::Primary).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.settings_open = false;
                            if let Some(id) = this.active_pane_id() {
                                this.focus_pane(id, window, cx);
                            }
                            cx.notify();
                        }),
                    ),
                )),
        )
    }

    fn render_confirm_close(&self, target: &CloseTarget, cx: &Context<Self>) -> impl IntoElement {
        let p = palette();
        let (heading, detail, confirm, pane) = match target {
            CloseTarget::Pane { id, label } => (
                "Close running terminal?",
                format!(
                    "A foreground command is still running in \"{label}\". Closing it will terminate that process group."
                ),
                "Close Pane",
                Some(*id),
            ),
            CloseTarget::Window { running } => (
                "Close Ember?",
                match running {
                    1 => "A command is still running in this window. Closing it will terminate that command.".to_string(),
                    n => format!(
                        "{n} commands are still running in this window. Closing it will terminate all of them."
                    ),
                },
                "Close Window",
                None,
            ),
        };
        modal_backdrop().child(
            modal_card(heading, 380.0)
                .child(div().text_xs().text_color(p.muted).child(detail))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            button_variant("confirm-cancel", "Cancel", ButtonVariant::Secondary)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.confirm_close = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            button_variant("confirm-kill", confirm, ButtonVariant::Danger)
                                .on_click(cx.listener(move |this, _, window, cx| match pane {
                                    Some(id) => this.force_close_pane(id, window, cx),
                                    None => window.remove_window(),
                                })),
                        ),
                ),
        )
    }
}

impl Render for EmberWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shared theme changes repaint every window; carry them into open panes.
        if self.applied_theme != Self::shared_theme() {
            self.restyle_panes(cx);
        }
        let p = palette();
        let body = if let Some(tab) = self.tabs.get(self.active_tab) {
            let multi_pane = tab.root.leaf_ids().len() > 1;
            self.render_pane_node(&tab.root, tab.active_pane, multi_pane, cx)
        } else {
            div().into_any_element()
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.canvas)
            .text_color(p.body)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_header(window, cx))
            .when(self.find_open, |el| el.child(self.render_find_bar(cx)))
            .when_some(self.status_notice.clone(), |el, msg| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(12.0))
                        .py(px(4.0))
                        .bg(p.raised)
                        .text_xs()
                        .text_color(p.alert)
                        .child(msg)
                        .child(
                            icon_button("dismiss-notice", Icon::Close, "Dismiss", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.status_notice = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
            })
            .child(div().flex_1().min_h_0().size_full().child(body))
            .when_some(self.context_menu.as_ref(), |el, menu| {
                el.child(self.render_context_menu(menu, window, cx))
            })
            .when(self.settings_open, |el| {
                el.child(self.render_settings_modal(cx))
            })
            .when_some(self.confirm_close.as_ref(), |el, state| {
                el.child(self.render_confirm_close(state, cx))
            })
            .children(resize_grips(window))
    }
}

/// Standard Ember window options with Linux client decorations and app ID.
pub fn ember_window_options(cx: &App) -> WindowOptions {
    let mut opts = bd_gui::client_window(cx);
    opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(1100.0), px(700.0)),
        cx,
    )));
    opts.app_id = Some("org.babydragon.ember".to_string());
    opts
}
