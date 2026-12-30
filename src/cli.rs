//! Command-line argument parser for `bd-ember`.

use std::ffi::OsString;
use std::path::PathBuf;

use bd_pty::ShellProfile;

use crate::config::ShellProfilePref;

/// Visual smoke-test mode for automated nested Wayland screenshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualDemo {
    /// Clean single default terminal with synthetic shell output.
    Main,
    /// Multi-tab window with horizontal & vertical split panes and ANSI colors.
    Splits,
    /// Native Settings surface + find bar demonstration.
    Settings,
}

/// Parsed CLI options for launching Ember.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliOptions {
    /// Optional initial working directory (`-d` / `--working-directory`).
    pub working_directory: Option<PathBuf>,
    /// Optional shell profile override (`--profile`).
    pub profile: Option<ShellProfilePref>,
    /// Optional initial window title (`--title`).
    pub title: Option<String>,
    /// Optional explicit command to run (`-e` / `--`).
    pub command: Option<ShellProfile>,
    /// Run non-GUI headless sanity check and exit.
    pub headless_check: bool,
    /// Show help and exit.
    pub show_help: bool,
    /// Optional visual smoke-test layout.
    pub visual_demo: Option<VisualDemo>,
}

/// Parse command-line arguments (excluding `argv[0]`).
pub fn parse_args<I, S>(args: I) -> Result<CliOptions, String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut opts = CliOptions::default();
    let mut iter = args.into_iter().map(Into::into);

    while let Some(arg) = iter.next() {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "-h" | "--help" => {
                opts.show_help = true;
                return Ok(opts);
            }
            "--headless-check" => {
                opts.headless_check = true;
            }
            "-d" | "--working-directory" => {
                let next = iter
                    .next()
                    .ok_or_else(|| "missing path after --working-directory".to_string())?;
                opts.working_directory = Some(PathBuf::from(next));
            }
            "--profile" => {
                let next = iter
                    .next()
                    .ok_or_else(|| "missing profile name after --profile".to_string())?;
                let name = next.to_string_lossy();
                let prof = ShellProfilePref::parse(&name)
                    .ok_or_else(|| format!("unknown shell profile '{name}'"))?;
                opts.profile = Some(prof);
            }
            "--title" => {
                let next = iter
                    .next()
                    .ok_or_else(|| "missing title after --title".to_string())?;
                opts.title = Some(next.to_string_lossy().into_owned());
            }
            "--visual-demo" => {
                let next = iter
                    .next()
                    .ok_or_else(|| "missing demo name after --visual-demo".to_string())?;
                opts.visual_demo = match next.to_string_lossy().as_ref() {
                    "main" => Some(VisualDemo::Main),
                    "splits" => Some(VisualDemo::Splits),
                    "settings" => Some(VisualDemo::Settings),
                    other => return Err(format!("unknown visual demo '{other}'")),
                };
            }
            "-e" | "--" => {
                let program = iter
                    .next()
                    .ok_or_else(|| "missing command after -e/--".to_string())?;
                let rest: Vec<OsString> = iter.collect();
                opts.command = Some(ShellProfile::Command {
                    program,
                    args: rest,
                });
                break;
            }
            other => {
                return Err(format!("unexpected argument '{other}'"));
            }
        }
    }

    Ok(opts)
}

/// Usage help text.
pub const HELP_TEXT: &str = "\
Usage: bd-ember [OPTIONS] [-- COMMAND [ARGS...]]

Options:
  -d, --working-directory <DIR>  Start shell in DIR
  --profile <NAME>               Shell profile: default, fish, bash, zsh, weft
  --title <TITLE>                Initial window title
  -e, -- <COMMAND> [ARGS...]     Execute literal command instead of default shell
  --headless-check               Validate PTY + libghostty-vt without opening a window
  -h, --help                     Print help
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_working_directory_profile_and_command() {
        let parsed = parse_args([
            "--working-directory",
            "/tmp",
            "--profile",
            "fish",
            "--",
            "/bin/echo",
            "hello",
        ]);
        assert!(parsed.is_ok());
        if let Ok(opts) = parsed {
            assert_eq!(opts.working_directory, Some(PathBuf::from("/tmp")));
            assert_eq!(opts.profile, Some(ShellProfilePref::Fish));
            assert_eq!(
                opts.command,
                Some(ShellProfile::Command {
                    program: "/bin/echo".into(),
                    args: vec!["hello".into()],
                })
            );
        }
    }
}
