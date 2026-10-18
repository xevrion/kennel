//! An app opened from Finder or the Dock gets launchd's environment, whose
//! PATH is /usr/bin:/bin:/usr/sbin:/sbin: no Homebrew, no ~/.local/bin, no
//! npm, so claude and codex would not be found. Every Mac terminal starts a
//! login shell, which reads .zprofile and .zshrc where those get added; this
//! asks that shell once for what it ends up with, as other editors on the
//! Mac do, and keeps it for the tabs and for finding programs.

use std::env;
use std::io::{IsTerminal, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

// A shell that takes longer than this (a startup file waiting on the
// network, say) is given up on, and kennel starts with what it has.
const LIMIT: Duration = Duration::from_secs(3);
// After the shell is done, how long its output may still take to arrive.
const DRAIN: Duration = Duration::from_millis(200);

// Called from main before any thread starts, since setting a variable
// while another thread reads the environment is undefined behaviour.
pub fn adopt_login_environment() {
    // Started from a terminal, kennel has that shell's environment already.
    if std::io::stdin().is_terminal() {
        return;
    }
    for (name, value) in login_environment() {
        // SAFETY: no other thread runs yet, but for the one reading the
        // shell's output, which never reads the environment.
        unsafe { env::set_var(name, value) };
    }
}

fn login_environment() -> Vec<(String, String)> {
    let marker = format!("__KENNEL_ENV_{}__", std::process::id());
    let (shell, _) = kennel::platform::default_shell();
    // -i as well as -l: nvm, pyenv and the like add to PATH in .zshrc, which
    // only an interactive shell reads. The marker separates the variables
    // from anything those files print.
    let child = Command::new(&shell)
        .args(["-l", "-i", "-c"])
        .arg(format!("printf '%s' {marker}; /usr/bin/env -0"))
        .current_dir(kennel::platform::home_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Vec::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        return Vec::new();
    };
    // Read on a thread, so a shell that never ends can't hold kennel up.
    let (sender, output) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < LIMIT => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    // Something the shell started in the background may hold its output
    // open; then the variables aren't worth waiting for.
    match output.recv_timeout(DRAIN) {
        Ok(bytes) => crate::platform::login_variables(&bytes, &marker),
        Err(_) => Vec::new(),
    }
}
