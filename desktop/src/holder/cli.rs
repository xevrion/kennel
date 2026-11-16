//! `kennel-desktop holder ...`: the holder itself (`serve`), and a small
//! client for trying it by hand and for the tests in tests/holder.rs. Each
//! command but `serve` and `attach` asks once and exits.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use kennel::state;

use super::{Size, Spawn, client, serve};
use crate::pty::PtyEvent;

const USAGE: &str = "\
usage: kennel-desktop holder serve
       kennel-desktop holder spawn ID [--size COLSxROWS] -- PROGRAM [ARG...]
       kennel-desktop holder list
       kennel-desktop holder attach ID [--since N] [--send TEXT] [--until TEXT]
       kennel-desktop holder kill ID
       kennel-desktop holder quit

A spike: the holder keeps programs running in terminals of its own after
the client that started them has gone. spawn starts the holder if it is not
running. attach prints what the program wrote after byte N (default: all the
holder kept) and then what it writes, until TEXT has come or it ends, then
says on stderr where it got to.";

pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let args: Vec<String> = args.into_iter().collect();
    match command(&args) {
        Ok(code) => code,
        Err(why) => {
            eprintln!("kennel-desktop holder: {why}");
            ExitCode::FAILURE
        }
    }
}

fn command(args: &[String]) -> Result<ExitCode, String> {
    let state_dir = state::dir();
    let (verb, rest) = args.split_first().ok_or(USAGE)?;
    match (verb.as_str(), rest) {
        ("serve", []) => {
            let server = serve::serve(&state_dir).map_err(|e| format!("could not listen: {e}"))?;
            // Another holder already runs for this folder; it is the one.
            if let Some(server) = server {
                server.wait();
            }
            Ok(ExitCode::SUCCESS)
        }
        ("spawn", [id, rest @ ..]) => {
            let (size, program) = spawn_args(rest)?;
            let (program, args) = program.split_first().ok_or("spawn needs a program")?;
            let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
            client::ensure(&state_dir)?;
            let spawn = Spawn {
                id: id.clone(),
                program: program.clone(),
                args: args.to_vec(),
                cwd,
                env: Vec::new(),
                size,
            };
            // The holder can decide to leave between the two; the next one
            // takes the tab.
            match client::spawn(&state_dir, &spawn) {
                Err(e) if e == super::QUITTING => {
                    client::ensure(&state_dir)?;
                    client::spawn(&state_dir, &spawn)?;
                }
                result => result?,
            }
            Ok(ExitCode::SUCCESS)
        }
        ("list", []) => {
            let listing = client::list(&state_dir)?;
            println!("{}", serde_json::to_string(&listing).unwrap_or_default());
            Ok(ExitCode::SUCCESS)
        }
        ("attach", [id, rest @ ..]) => attach(&state_dir, id, rest),
        ("kill", [id]) => client::kill(&state_dir, id).map(|()| ExitCode::SUCCESS),
        ("quit", []) => client::quit(&state_dir).map(|()| ExitCode::SUCCESS),
        _ => Err(USAGE.into()),
    }
}

fn spawn_args(args: &[String]) -> Result<(Size, &[String]), String> {
    let mut size = Size::default();
    let mut rest = args;
    loop {
        match rest {
            [flag, value, more @ ..] if flag == "--size" => {
                size = parse_size(value).ok_or("--size is COLSxROWS, like 80x24")?;
                rest = more;
            }
            [dashes, program @ ..] if dashes == "--" => return Ok((size, program)),
            _ => return Err("spawn ID [--size COLSxROWS] -- PROGRAM [ARG...]".into()),
        }
    }
}

fn parse_size(text: &str) -> Option<Size> {
    let (cols, rows) = text.split_once('x')?;
    let size = Size {
        cols: cols.parse().ok()?,
        rows: rows.parse().ok()?,
    };
    (size.cols > 1 && size.rows > 0).then_some(size)
}

fn attach(state_dir: &Path, id: &str, args: &[String]) -> Result<ExitCode, String> {
    let mut since = 0;
    let mut send = None;
    let mut until = None;
    let mut rest = args;
    while let [flag, value, more @ ..] = rest {
        match flag.as_str() {
            "--since" => since = value.parse().map_err(|_| "--since takes a byte count")?,
            "--send" => send = Some(value.clone()),
            "--until" => until = Some(value.clone()),
            _ => return Err(format!("attach does not take {flag}")),
        }
        rest = more;
    }
    if !rest.is_empty() {
        return Err(format!("attach does not take {}", rest[0]));
    }
    let (held, events) = client::attach(state_dir, id, since, None)?;
    eprintln!(
        "from {}{}",
        held.attached.from,
        if held.attached.missed {
            " (some was let go)"
        } else {
            ""
        }
    );
    if let Some(text) = send {
        held.send(format!("{text}\r").as_bytes());
    }
    let mut seen = Vec::new();
    let mut out = std::io::stdout().lock();
    let mut exited = None;
    while let Ok(event) = events.recv_blocking() {
        match event {
            PtyEvent::Output(bytes) => {
                let _ = out.write_all(&bytes);
                let _ = out.flush();
                seen.extend_from_slice(&bytes);
                let found = until
                    .as_deref()
                    .is_some_and(|until| String::from_utf8_lossy(&seen).contains(until));
                if found {
                    break;
                }
            }
            // Its last words came before this.
            PtyEvent::Exited(code) => {
                exited = Some(code);
                break;
            }
        }
    }
    // What this printed, not what had arrived behind it.
    let at = held.attached.from + seen.len() as u64;
    drop(held);
    match exited {
        Some(code) => eprintln!("at {at}, exited {code}"),
        None => eprintln!("at {at}"),
    }
    Ok(ExitCode::SUCCESS)
}
