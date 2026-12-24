//! Shows long output in a pager.

use std::{env, io::{ErrorKind, IsTerminal, Result, Write}, process::{Command, Stdio}};

use colored::Colorize;

const DEFAULT_PAGER: &str = if cfg!(windows) { "less" } else { "more" };

/// Prints the text, in a pager if the output is a terminal and nothing speaks against it.
pub fn page(text: &str, no_pager: bool) -> Result<()> {
    if no_pager || env::var_os("NOPAGER").is_some() || !std::io::stdout().is_terminal() {
        return print(text);
    }

    let user_pager = env::var("PAGER").ok().filter(|pager| !pager.trim().is_empty());
    let has_user_pager = user_pager.is_some();
    let mut command = command(user_pager);

    if env::var_os("LESS").is_none() {
        command.env("LESS", "R");  // shows colors
    }
    if cfg!(windows) && env::var_os("LESSCHARSET").is_none() {
        command.env("LESSCHARSET", "utf-8");
    }

    let mut child = match command.stdin(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(error) => {
            // The default pager may not be installed, which is no mistake of the user.
            if has_user_pager {
                eprintln!("{}: The pager \"{}\" from PAGER can't be started: {}", "warning".yellow(), command.get_program().to_string_lossy(), error);
            }

            return print(text);
        }
    };

    // Otherwise Ctrl+C would end dlog but not the pager, which would then share the terminal
    // with the shell. Must come after the start of the pager, which would inherit it.
    ignore_ctrl_c();

    if let Some(mut stdin) = child.stdin.take() {
        ignore_broken_pipe(stdin.write_all(text.as_bytes()))?;
    }

    child.wait().map(|_| ())
}

/// Prints the text. It is not an error if whoever reads it stops early, as `head` does.
pub fn print(text: &str) -> Result<()> {
    let mut stdout = std::io::stdout();

    ignore_broken_pipe(stdout.write_all(text.as_bytes()).and_then(|_| stdout.flush()))
}

/// Creates the command for the given pager, which can contain arguments.
fn command(pager: Option<String>) -> Command {
    let pager = pager.unwrap_or_default();
    let mut words = pager.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or(DEFAULT_PAGER));
    command.args(words);

    command
}

fn ignore_broken_pipe(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result
    }
}

#[cfg(unix)]
fn ignore_ctrl_c() {
    extern "C" {
        fn signal(signal: i32, handler: usize) -> usize;
    }

    const SIGINT: i32 = 2;
    const SIG_IGN: usize = 1;

    unsafe { signal(SIGINT, SIG_IGN); }
}

#[cfg(windows)]
fn ignore_ctrl_c() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: usize, add: i32) -> i32;
    }

    // No handler means to ignore Ctrl+C.
    unsafe { SetConsoleCtrlHandler(0, 1); }
}

#[cfg(test)]
mod test {
    use super::*;

    fn words(pager: Option<&str>) -> Vec<String> {
        let command = command(pager.map(String::from));

        Some(command.get_program()).into_iter().chain(command.get_args())
            .map(|word| word.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn test_command() {
        assert_eq!(words(None), vec![DEFAULT_PAGER]);
        assert_eq!(words(Some("")), vec![DEFAULT_PAGER]);
        assert_eq!(words(Some("most")), vec!["most"]);
        assert_eq!(words(Some("less -S  --mouse")), vec!["less", "-S", "--mouse"]);
    }

    #[test]
    fn test_broken_pipe_is_no_error() {
        assert!(ignore_broken_pipe(Err(ErrorKind::BrokenPipe.into())).is_ok());
        assert!(ignore_broken_pipe(Err(ErrorKind::NotFound.into())).is_err());
    }
}
