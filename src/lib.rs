//! The parts of kennel that don't depend on how it is drawn: providers, custom
//! agents and their launch commands, the tab state file and its folders, the
//! sets of tabs saved to open again, the tabs closed lately, the session scan
//! and search, the brief a session hands to another agent or account, what a
//! session outside kennel is doing, git branches and worktrees, the copies of
//! project folders that undo restores from, racing one task across agents in
//! worktrees, a turn's receipt as Markdown, key
//! encoding, the terminal emulator wrapper, the status read from bells and
//! output for agents that don't report it, and the text a tab is watched for.
//! The desktop app is built on them.

pub mod accounts;
pub mod agents;
pub mod calls;
pub mod changes;
pub mod closed;
pub mod commits;
pub mod edits;
pub mod facts;
pub mod file_links;
pub mod filter;
pub mod folders;
pub mod formats;
pub mod git;
pub mod handoff;
pub mod hints;
pub mod keys;
pub mod launch;
pub mod paths;
pub mod platform;
pub mod program_status;
pub mod provider;
pub mod race;
pub mod receipt;
pub mod resume;
pub mod risk;
pub mod search;
pub mod sessions;
pub mod sets;
pub mod share;
pub mod signs;
pub mod snapshots;
pub mod spaces;
pub mod state;
pub mod still;
pub mod term;
pub mod text;
pub mod turn;
pub mod watch;

#[cfg(test)]
mod transcript_fixtures;
