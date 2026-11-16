//! The git branches and stash a copy saw, so undo can bring back commits an
//! agent's `git reset --hard HEAD~3`, `git branch -D`, `git stash drop` or a
//! bad rebase left behind. The copies leave `.git` out (walk.rs); this reads
//! only where its branches and stash point, from the files git keeps, the
//! way src/git.rs reads the branch, with no git process. The commits
//! themselves stay in the repository, usually for weeks, until git's own
//! clean-up removes ones nothing points to.
//!
//! Bringing one back (`bring_back`) only ever adds: a new branch at the old
//! commit, or the stash entry put back in the list. It never moves a branch
//! that is there or the checkout, so it can't lose anything either.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::git::{self, Checkout};

// Where a repository's branches and stash pointed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refs {
    // Each branch by its name under refs/heads, and its commit.
    #[serde(default)]
    pub branches: BTreeMap<String, String>,
    // The stash, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stash: Vec<Stash>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stash {
    pub commit: String,
    pub message: String,
}

// The refs of the repository `folder` is in. None outside one, and for a
// repository that keeps its refs in a reftable, which this doesn't read.
pub fn read(folder: &Path) -> Option<Refs> {
    let checkout = Checkout::find(folder)?;
    let common = checkout.common_dir();
    if common.join("reftable").exists() {
        return None;
    }
    let mut branches = BTreeMap::new();
    if let Ok(packed) = fs::read_to_string(common.join("packed-refs")) {
        for line in packed.lines() {
            if let Some((sha, name)) = line.split_once(' ')
                && is_sha(sha)
                && let Some(name) = name.strip_prefix("refs/heads/")
            {
                branches.insert(name.to_string(), sha.to_string());
            }
        }
    }
    // A loose ref is newer than a packed one of the same name.
    loose(&common.join("refs").join("heads"), "", &mut branches);
    Some(Refs {
        branches,
        stash: stash(&common),
    })
}

fn loose(dir: &Path, prefix: &str, out: &mut BTreeMap<String, String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let path = entry.path();
        if path.is_dir() {
            loose(&path, &format!("{name}/"), out);
        } else if let Ok(text) = fs::read_to_string(&path)
            && is_sha(text.trim())
        {
            out.insert(name, text.trim().to_string());
        }
    }
}

// The stash's entries, from its reflog: one line each, oldest first,
// "<old> <new> <who> <when> <zone>\t<message>".
fn stash(common: &Path) -> Vec<Stash> {
    let log = fs::read_to_string(common.join("logs").join("refs").join("stash"));
    let mut out: Vec<Stash> = log
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (head, message) = line.split_once('\t').unwrap_or((line, ""));
            let commit = head.split(' ').nth(1)?;
            is_sha(commit).then(|| Stash {
                commit: commit.to_string(),
                message: message.to_string(),
            })
        })
        .collect();
    out.reverse();
    // A stash with no reflog still has its newest entry.
    if out.is_empty()
        && let Ok(text) = fs::read_to_string(common.join("refs").join("stash"))
        && is_sha(text.trim())
    {
        out.push(Stash {
            commit: text.trim().to_string(),
            message: String::new(),
        });
    }
    out
}

fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

// What happened to a branch or a stash entry a copy saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefChange {
    // The branch is at another commit now, and `lost` commits it had are on
    // no branch it is on now (a reset, a rebase).
    Moved {
        branch: String,
        from: String,
        to: String,
        lost: usize,
    },
    Deleted {
        branch: String,
        at: String,
    },
    // No longer in the stash.
    Dropped(Stash),
}

impl RefChange {
    // "main moved from a1b2c3d to 9f8e7d6, 3 commits off it", for the
    // timeline.
    pub fn describe(&self) -> String {
        match self {
            RefChange::Moved {
                branch,
                from,
                to,
                lost,
            } => {
                let commits = if *lost == 1 { "commit" } else { "commits" };
                format!(
                    "{branch} moved from {} to {}, {lost} {commits} off it",
                    short(from),
                    short(to)
                )
            }
            RefChange::Deleted { branch, at } => {
                format!("Branch {branch} deleted, it was at {}", short(at))
            }
            // A pop and a drop leave the stash the same way, so it can't
            // tell which.
            RefChange::Dropped(stash) if stash.message.is_empty() => {
                format!("Stash {} popped or dropped", short(&stash.commit))
            }
            RefChange::Dropped(stash) => {
                format!("Stash \"{}\" popped or dropped", stash.message)
            }
        }
    }
}

pub fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

// What changed from `old` to `now`, without asking git anything: a branch
// that moved at all, one deleted, a stash entry gone. `Moved::lost` is 0
// here; `changes` fills it in and drops the moves that lost nothing.
pub fn diff(old: &Refs, now: &Refs) -> Vec<RefChange> {
    let mut out = Vec::new();
    for (branch, at) in &old.branches {
        match now.branches.get(branch) {
            Some(to) if to == at => {}
            Some(to) => out.push(RefChange::Moved {
                branch: branch.clone(),
                from: at.clone(),
                to: to.clone(),
                lost: 0,
            }),
            None => out.push(RefChange::Deleted {
                branch: branch.clone(),
                at: at.clone(),
            }),
        }
    }
    for entry in &old.stash {
        if !now.stash.iter().any(|s| s.commit == entry.commit) {
            out.push(RefChange::Dropped(entry.clone()));
        }
    }
    out
}

// For each copy's refs, what was lost since in the repository `folder` is
// in, as it is now: moves that left commits behind (counted with git, each
// pair once), deleted branches whose commit is still there, and dropped
// stash entries still there. Moves that only added commits are left out:
// that is work, not damage. So is a branch's old commit that a branch
// points at now and didn't in the copy, which is what bringing it back
// makes, so its row goes then.
pub fn changes(folder: &Path, copies: &[Option<&Refs>]) -> Vec<Vec<RefChange>> {
    let now = read(folder);
    let mut counted: HashMap<(String, String), Option<usize>> = HashMap::new();
    let mut there: HashMap<String, bool> = HashMap::new();
    let mut exists = |sha: &str| {
        *there
            .entry(sha.to_string())
            .or_insert_with(|| git::has_commit(folder, sha))
    };
    copies
        .iter()
        .map(|old| {
            let (Some(old), Some(now)) = (old, &now) else {
                return Vec::new();
            };
            let pointed = |sha: &str| {
                (now.branches.iter())
                    .any(|(name, at)| at == sha && old.branches.get(name) != Some(at))
            };
            diff(old, now)
                .into_iter()
                .filter_map(|change| match change {
                    RefChange::Moved { ref from, .. } if pointed(from) => None,
                    RefChange::Deleted { ref at, .. } if pointed(at) => None,
                    RefChange::Moved {
                        branch, from, to, ..
                    } => {
                        let lost = *counted
                            .entry((from.clone(), to.clone()))
                            .or_insert_with(|| git::commits_between(folder, &to, &from));
                        let lost = lost.filter(|n| *n > 0)?;
                        Some(RefChange::Moved {
                            branch,
                            from,
                            to,
                            lost,
                        })
                    }
                    RefChange::Deleted { ref at, .. } => exists(at).then_some(change),
                    RefChange::Dropped(ref stash) => exists(&stash.commit).then_some(change),
                })
                .collect()
        })
        .collect()
}

// Puts what `change` lost back as something new: a branch named
// "<branch>-before-<short sha>" at the old commit, or the stash entry back
// in the stash. Nothing that is there moves. Says what it made. Done once
// already (a second click before the list is read again), it makes nothing
// and says where the commit is.
pub fn bring_back(folder: &Path, change: &RefChange) -> Result<String, String> {
    let now = read(folder).unwrap_or_default();
    match change {
        RefChange::Moved { branch, from, .. } | RefChange::Deleted { branch, at: from } => {
            let name = format!("{branch}-before-{}", short(from));
            if now.branches.get(&name) == Some(from) {
                return Ok(format!("Branch {name} is at {} already", short(from)));
            }
            if !git::has_commit(folder, from) {
                return Err(format!("git no longer has commit {}", short(from)));
            }
            git::create_branch(folder, &name, from)?;
            Ok(format!("Made branch {name} at {}", short(from)))
        }
        RefChange::Dropped(stash) => {
            if now.stash.iter().any(|s| s.commit == stash.commit) {
                return Ok(format!(
                    "Stash {} is in the stash already",
                    short(&stash.commit)
                ));
            }
            if !git::has_commit(folder, &stash.commit) {
                return Err(format!("git no longer has stash {}", short(&stash.commit)));
            }
            let message = match stash.message.is_empty() {
                true => "brought back by kennel".to_string(),
                false => stash.message.clone(),
            };
            git::store_stash(folder, &stash.commit, &message)?;
            Ok(format!("Put stash {} back", short(&stash.commit)))
        }
    }
}
