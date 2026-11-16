// `kennel-desktop usage [FOLDER] [--since 7d] [--by project] [--json]`:
// which project and which session used how much of what each account used
// over the last days, read from the Claude and Codex transcripts on this
// machine (kennel::share::History). Every figure is a share of one
// account's token weight, as the brake reads it, never a percent of a plan
// and never a mix of two accounts. Read only, like `why`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use kennel::git::Checkout;
use kennel::share::{self, History, Project, Used};
use kennel::text::{self, days_from_civil, mask_secrets};
use kennel::{launch, paths, platform as core};
use serde_json::{Value, json};

use crate::clock::MONTHS;
use crate::platform;
use crate::why;

pub const ARG: &str = "usage";

// Said wherever a figure is.
pub const ESTIMATED: &str = "Estimated from token counts; plans don't publish how they count.";
// Sessions listed under each project, and characters of a prompt.
const UNDER: usize = 3;
const PROMPT: usize = 60;
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

pub const USAGE: &str = "\
usage: kennel-desktop usage [FOLDER] [--since 7d|14d|30d] [--by project|session|day] [--json]

What the claude and codex sessions on this machine used over the last days
(default 7, at most 30, today included), as each one's share of what its
account used: by project (the default), each with the sessions that used the
most, by session, or by day. Each account (a claude or codex config folder)
is a whole of its own, under its own heading when there are more. With
FOLDER, only its project's sessions are listed, still as shares of their
account's whole. Estimated from token counts; plans don't publish how they
count. Read from the sessions' transcripts; nothing is changed or kept.

--since N d  the last N days: 7d, 14d or 30d
--by WHAT    project, session or day
--json       the same as JSON, for scripts";

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Project,
    Session,
    Day,
}

#[derive(Debug, PartialEq)]
struct Ask {
    folder: Option<PathBuf>,
    days: i64,
    by: By,
    json: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Ask>, String> {
    let mut ask = Ask {
        folder: None,
        days: 7,
        by: By::Project,
        json: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str, inline: Option<&str>| match inline {
            Some(v) => Ok(v.to_string()),
            None => args.next().ok_or(format!("{name} needs a value")),
        };
        let (name, inline) = match arg.split_once('=') {
            Some((name, v)) if name.starts_with("--") => (name, Some(v)),
            _ => (arg.as_str(), None),
        };
        match name {
            "-h" | "--help" => return Ok(None),
            "--json" if inline.is_none() => ask.json = true,
            "--since" => ask.days = days(&value(name, inline)?)?,
            "--by" => {
                ask.by = match value(name, inline)?.as_str() {
                    "project" => By::Project,
                    "session" => By::Session,
                    "day" => By::Day,
                    other => return Err(format!("--by {other}: say project, session or day")),
                }
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if ask.folder.is_some() => return Err("one folder at a time".into()),
            _ => ask.folder = Some(PathBuf::from(arg)),
        }
    }
    Ok(Some(ask))
}

// The days `usage` and the library's usage view go back, the most no more
// than the history kept (share::HISTORY_DAYS).
pub(crate) const DAYS: [i64; 3] = [7, 14, 30];

// "7d" as 7, one of DAYS.
fn days(text: &str) -> Result<i64, String> {
    text.strip_suffix('d')
        .and_then(|n| n.parse::<i64>().ok())
        .filter(|n| DAYS.contains(n))
        .ok_or_else(|| format!("--since {text}: say 7d, 14d or 30d"))
}

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let ask = match parse(args) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop usage: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let home = launch::home();
    let folder = match &ask.folder {
        Some(folder) => {
            let folder = paths::expand_home(&folder.to_string_lossy(), &home);
            let folder = match std::env::current_dir() {
                Ok(here) if folder.is_relative() => here.join(folder),
                _ => folder,
            };
            if !folder.is_dir() {
                eprintln!("kennel-desktop usage: {} is not a folder", folder.display());
                return ExitCode::FAILURE;
            }
            Some(project_of(&core::canonical(&folder), &home))
        }
        None => None,
    };
    let now = share::now();
    let since = share::days_back(ask.days, now, &tz_offset);
    let roots = why::accounts(&home);
    let stop = AtomicBool::new(false);
    let Some(history) = History::read(&roots, since, now, &tz_offset, &stop) else {
        return ExitCode::FAILURE;
    };
    let projects = history.projects(|cwd| project_of(cwd, &home));
    let report = Report {
        history: &history,
        projects,
        folder,
        home,
    };
    let mut out = io::stdout().lock();
    // Output that stops being read (`| head`) ends it quietly.
    let _ = match ask.json {
        true => writeln!(out, "{}", report.json(ask.by)),
        false => report.print(&mut out, ask.by),
    };
    ExitCode::SUCCESS
}

// The project a folder belongs to: the git checkout it is in, a worktree's
// own clone, so a repository's subfolders and worktrees are one project.
// A checkout at or above the home folder (dotfiles kept in git) would take
// in every folder, so it doesn't count. The library groups by it too.
pub(crate) fn project_of(cwd: &Path, home: &Path) -> PathBuf {
    match Checkout::find(cwd) {
        Some(checkout) if !home.starts_with(&checkout.top) => checkout.main(),
        _ => cwd.to_path_buf(),
    }
}

// How far the local clock is ahead of UTC at `now`, in seconds, to the
// minute. History asks it once an hour of the window, so a change of
// clocks in the window moves each day's midnight with it.
pub(crate) fn tz_offset(now: i64) -> i64 {
    let Some(at) = platform::time::local(now) else {
        return 0;
    };
    let local = days_from_civil(at.year.into(), at.month.into(), at.day.into()) * 86_400
        + i64::from(at.hour) * 3600
        + i64::from(at.minute) * 60;
    local - (now - now.rem_euclid(60))
}

// "12%", or "<1%" for a little that would round to nothing.
pub(crate) fn percent(share: f64) -> String {
    match share {
        s if s <= 0. => "0%".into(),
        s if s < 0.5 => "<1%".into(),
        s => format!("{}%", s.round()),
    }
}

// A day by its number since 1970, as "nov 10" and "2026-11-10".
fn day_name(day: i64) -> String {
    let (_, m, d) = text::civil_from_days(day);
    format!("{} {d}", MONTHS[(m - 1).clamp(0, 11) as usize])
}

fn day_iso(day: i64) -> String {
    let (y, m, d) = text::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

// One character per day, as tall as that day's use against the busiest,
// and a dot for a day with none.
fn bars(by_day: &[f64]) -> String {
    let most = by_day.iter().copied().fold(0., f64::max);
    by_day
        .iter()
        .map(|&w| match w {
            w if w <= 0. || most <= 0. => '·',
            w => BARS[(((w / most) * 8.).ceil() as usize).clamp(1, 8) - 1],
        })
        .collect()
}

// Anything from a transcript printed on one line: secrets masked, cut to
// fit, and control characters shown, not sent to the terminal.
fn shown(text: &str, width: usize) -> String {
    let one_line = mask_secrets(text).replace(['\n', '\t', '\r'], " ");
    text::fit(&text::visible(&one_line), width)
}

fn round(share: f64) -> f64 {
    (share * 10.).round() / 10.
}

struct Report<'a> {
    history: &'a History,
    projects: Vec<Project>,
    // Only this project's sessions are listed.
    folder: Option<PathBuf>,
    home: PathBuf,
}

impl Report<'_> {
    fn listed(&self) -> impl Iterator<Item = &Project> {
        self.projects
            .iter()
            .filter(|p| self.folder.as_ref().is_none_or(|f| *f == p.folder))
    }

    // The accounts a listed project is in, in their order. Projects come
    // sorted by account, so each is there once.
    fn accounts(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.listed().map(|p| p.account).collect();
        out.dedup();
        out
    }

    fn in_account(&self, account: usize) -> impl Iterator<Item = &Project> {
        self.listed().filter(move |p| p.account == account)
    }

    fn project_name(&self, folder: &Path) -> String {
        folder.file_name().map_or_else(
            || paths::tilde(folder, &self.home),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    // The name as the text prints it. It comes from a transcript's `cwd`,
    // so a control character in it is shown, not sent to the terminal; the
    // JSON keeps it, escaped.
    fn printed_name(&self, folder: &Path) -> String {
        text::visible(&self.project_name(folder)).into_owned()
    }

    // "claude ~/.claude", over an account's lines.
    fn account_name(&self, account: usize) -> String {
        let a = &self.history.accounts[account];
        let config = paths::tilde(&a.config, &self.home);
        format!("{} {}", a.provider.label(), text::visible(&config))
    }

    fn sessions(&self, account: usize) -> Vec<&Used> {
        let mut out: Vec<usize> = self
            .in_account(account)
            .flat_map(|p| p.sessions.iter().copied())
            .collect();
        out.sort_unstable();
        out.iter().map(|&i| &self.history.sessions[i]).collect()
    }

    fn print(&self, out: &mut impl Write, by: By) -> io::Result<()> {
        let h = self.history;
        let last = h.first_day + h.days as i64 - 1;
        writeln!(
            out,
            "Last {} days, {} to {}. {ESTIMATED}",
            h.days,
            day_name(h.first_day),
            day_name(last)
        )?;
        writeln!(
            out,
            "Each share is of what its account used; accounts aren't added together."
        )?;
        for skipped in &h.unread {
            writeln!(out, "note: {}", skipped.message())?;
        }
        if h.sessions.is_empty() {
            return writeln!(out, "No token counts in the last {} days", h.days);
        }
        if let Some(folder) = &self.folder
            && self.accounts().is_empty()
        {
            let name = self.printed_name(folder);
            return writeln!(
                out,
                "No token counts for {name} in the last {} days",
                h.days
            );
        }
        let width = self
            .listed()
            .map(|p| self.printed_name(&p.folder).chars().count())
            .max()
            .unwrap_or(0)
            .min(24);
        for account in self.accounts() {
            writeln!(out)?;
            writeln!(out, "{}", self.account_name(account))?;
            self.print_account(out, by, account, width)?;
        }
        Ok(())
    }

    fn print_account(
        &self,
        out: &mut impl Write,
        by: By,
        account: usize,
        width: usize,
    ) -> io::Result<()> {
        let h = self.history;
        let percent_of = |w: f64| percent(h.percent(account, w));
        match by {
            By::Project => {
                for p in self.in_account(account) {
                    let name = text::fit(&self.printed_name(&p.folder), width);
                    writeln!(
                        out,
                        "  {name:<width$}  {:>4}  {}  {}",
                        percent_of(p.weight),
                        bars(&p.by_day),
                        count(p.sessions.len(), "session"),
                    )?;
                    for &i in p.sessions.iter().take(UNDER) {
                        writeln!(out, "    {}", self.session_line(&h.sessions[i]))?;
                    }
                    if let Some(more) = p.sessions.len().checked_sub(UNDER).filter(|n| *n > 0) {
                        writeln!(out, "    and {more} more")?;
                    }
                }
            }
            By::Session => {
                for used in self.sessions(account) {
                    let project = project_of(&used.session.cwd, &self.home);
                    let name = text::fit(&self.printed_name(&project), width);
                    writeln!(out, "  {name:<width$}  {}", self.session_line(used))?;
                }
            }
            By::Day => {
                let mut days = vec![0.; h.days];
                for p in self.in_account(account) {
                    for (day, w) in days.iter_mut().zip(&p.by_day) {
                        *day += w;
                    }
                }
                for (n, w) in days.iter().enumerate() {
                    let mut top: Vec<(&Project, f64)> = self
                        .in_account(account)
                        .map(|p| (p, p.by_day[n]))
                        .filter(|(_, w)| *w > 0.)
                        .collect();
                    top.sort_by(|a, b| b.1.total_cmp(&a.1));
                    let top: Vec<String> = top
                        .iter()
                        .take(UNDER)
                        .map(|(p, w)| {
                            format!("{} {}", self.printed_name(&p.folder), percent_of(*w))
                        })
                        .collect();
                    writeln!(
                        out,
                        "  {:<6}  {:>4}  {}",
                        day_name(h.first_day + n as i64),
                        percent_of(*w),
                        top.join(", ")
                    )?;
                }
            }
        }
        Ok(())
    }

    // "21%   41 calls  "fix the login flow"  <id>"
    fn session_line(&self, used: &Used) -> String {
        let s = &used.session;
        format!(
            "{:>4}  {:>9}  \"{}\"  {}",
            percent(self.history.percent(used.account, used.weight)),
            count(used.calls, "call"),
            shown(&s.title, PROMPT),
            text::visible(&s.id),
        )
    }

    fn json(&self, by: By) -> Value {
        let h = self.history;
        let session = |used: &Used| {
            let s = &used.session;
            json!({
                "session": s.id,
                "cwd": s.cwd,
                // Often the first prompt, so masked as `why` masks it.
                "title": mask_secrets(&s.title),
                "calls": used.calls,
                "share": round(h.percent(used.account, used.weight)),
            })
        };
        let dates: Vec<String> = (0..h.days as i64)
            .map(|n| day_iso(h.first_day + n))
            .collect();
        let shares = |account: usize, by_day: &[f64]| -> Vec<f64> {
            by_day
                .iter()
                .map(|w| round(h.percent(account, *w)))
                .collect()
        };
        let accounts: Vec<Value> = self
            .accounts()
            .into_iter()
            .map(|account| {
                let a = &h.accounts[account];
                let mut out = json!({
                    "agent": a.provider.label(),
                    "account": a.config,
                });
                match by {
                    By::Project => {
                        out["projects"] = self
                            .in_account(account)
                            .map(|p| {
                                json!({
                                    "project": p.folder,
                                    "name": self.project_name(&p.folder),
                                    "share": round(h.percent(account, p.weight)),
                                    "by_day": shares(account, &p.by_day),
                                    "sessions": p.sessions.iter().map(|&i| session(&h.sessions[i])).collect::<Vec<_>>(),
                                })
                            })
                            .collect();
                    }
                    By::Session => {
                        out["sessions"] = self.sessions(account).into_iter().map(session).collect();
                    }
                    By::Day => {
                        out["by_day"] = dates
                            .iter()
                            .enumerate()
                            .map(|(n, date)| {
                                let projects: Vec<Value> = self
                                    .in_account(account)
                                    .filter(|p| p.by_day[n] > 0.)
                                    .map(|p| {
                                        json!({
                                            "project": p.folder,
                                            "share": round(h.percent(account, p.by_day[n])),
                                        })
                                    })
                                    .collect();
                                let all: f64 = self.in_account(account).map(|p| p.by_day[n]).sum();
                                json!({"date": date, "share": round(h.percent(account, all)), "projects": projects})
                            })
                            .collect();
                    }
                }
                out
            })
            .collect();
        json!({
            "since": why::iso(h.since * 1000),
            "days": dates,
            "folder": self.folder,
            "note": ESTIMATED,
            "unread": h.unread.iter().map(|k| json!({
                "agent": k.provider.label(),
                "version": k.version,
                "sessions": k.sessions,
                "message": k.message(),
            })).collect::<Vec<_>>(),
            "accounts": accounts,
        })
    }
}

fn count(n: usize, what: &str) -> String {
    match n {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(line: &str) -> Result<Option<Ask>, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn folders_days_and_groupings_are_read() {
        let asked = ask("~/api --since 14d --by session --json")
            .unwrap()
            .unwrap();
        assert_eq!(
            asked,
            Ask {
                folder: Some("~/api".into()),
                days: 14,
                by: By::Session,
                json: true,
            }
        );
        assert_eq!(ask("--since=30d").unwrap().unwrap().days, 30);
        // Never further back than the history kept.
        assert!(DAYS.iter().all(|&d| d <= share::HISTORY_DAYS));
        assert_eq!(ask("").unwrap().unwrap().days, 7);
        assert_eq!(ask("--by day").unwrap().unwrap().by, By::Day);
        assert!(ask("--help").unwrap().is_none());
        for wrong in [
            "--since 31d",
            "--since 3d",
            "--since 2w",
            "--since",
            "--by week",
            "a b",
            "--x",
        ] {
            assert!(ask(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_day_with_nothing_is_a_dot_and_the_busiest_a_full_bar() {
        assert_eq!(bars(&[0., 1., 8., 4.]), "·▁█▄");
        assert_eq!(bars(&[0., 0.]), "··");
    }

    #[test]
    fn a_little_reads_as_under_one_percent() {
        assert_eq!(percent(0.), "0%");
        assert_eq!(percent(0.2), "<1%");
        assert_eq!(percent(37.6), "38%");
    }

    #[test]
    fn prompts_print_on_one_line_with_no_escapes_or_secrets() {
        let printed = shown(
            "fix \x1b]52;c;aGk=\x07 it\nnow sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123",
            200,
        );
        assert!(!printed.chars().any(char::is_control), "{printed:?}");
        assert!(!printed.contains("abcdefghijklmnop"), "{printed:?}");
    }

    #[test]
    fn folder_names_print_with_no_escapes() {
        let history = History::default();
        let report = Report {
            history: &history,
            projects: Vec::new(),
            folder: None,
            home: PathBuf::from("/home/me"),
        };
        let name = report.printed_name(Path::new("/home/me/a\x1b]52;c;aGk=\x07b"));
        assert!(!name.chars().any(char::is_control), "{name:?}");
        assert!(name.starts_with('a'), "{name:?}");
    }

    #[test]
    fn the_local_offset_is_whole_minutes() {
        assert_eq!(tz_offset(share::now()) % 60, 0);
    }
}
