//! Ember — Baby Dragon's native GPU-rendered terminal emulator.

mod app;
mod cli;
mod config;
mod layout;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bd_pty::ShellProfile;
use bd_terminal_view::{RenderSnapshot, TerminalConfig, TerminalCore, runtime_version};
use gpui::AppContext;

use crate::app::{EmberWindow, ember_window_options};
use crate::cli::{HELP_TEXT, parse_args};
use crate::config::EmberConfig;

fn main() {
    let cli = match parse_args(std::env::args_os().skip(1)) {
        Ok(opts) => opts,
        Err(err) => {
            eprintln!("bd-ember: {err}\n\n{HELP_TEXT}");
            std::process::exit(2);
        }
    };

    if cli.show_help {
        print!("{HELP_TEXT}");
        return;
    }

    if cli.headless_check {
        if let Err(err) = run_headless_check() {
            eprintln!("bd-ember headless-check failed: {err}");
            std::process::exit(1);
        }
        println!("bd-ember headless-check: OK");
        return;
    }

    bd_gui::application().run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        bd_gui::start_theme_sync(cx, bd_gui::DesktopTheme::Vesper, None);
        let opts = ember_window_options(cx);
        let opened = cx.open_window(opts, move |window, cx| {
            window.set_window_title("Ember");
            cx.new(|cx| EmberWindow::new(cli, window, cx))
        });
        cx.spawn(async move |cx| match opened.await {
            Ok(_) => cx.update(|cx| cx.activate(true)),
            Err(err) => {
                eprintln!("bd-ember: cannot open window: {err}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

fn run_headless_check() -> Result<(), String> {
    let ver = runtime_version().map_err(|e| format!("libghostty-vt version: {e}"))?;
    if ver.major != 1 || ver.minor < 1 {
        return Err(format!("unsupported libghostty-vt {ver:?}"));
    }
    let _ = EmberConfig::default().sanitized();

    let cfg = TerminalConfig {
        shell: ShellProfile::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "printf 'EMBER_HEADLESS_OK\\n'".into()],
        },
        ..Default::default()
    };
    let core = TerminalCore::spawn(&cfg, 80, 24, 8, 16, Arc::new(|| {}))
        .map_err(|e| format!("spawn terminal core: {e}"))?;
    let mut snap = RenderSnapshot::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        core.sync_snapshot(&mut snap);
        if snap
            .lines
            .iter()
            .any(|l| l.plain_text.contains("EMBER_HEADLESS_OK"))
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("timed out waiting for PTY output".to_string())
}
