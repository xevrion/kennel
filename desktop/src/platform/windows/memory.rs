//! What a tab's programs use. 3b reads it through Toolhelp32 and
//! GetProcessMemoryInfo; until then every reading is unknown, which shows no
//! figure and never sleeps a tab on a guess.

use crate::platform::{Reading, Sample};

pub fn sample(roots: &[(u64, u32)]) -> Sample {
    Sample {
        own: None,
        tabs: roots
            .iter()
            .map(|&(tab, pid)| (tab, pid, Reading::default()))
            .collect(),
    }
}

// 3b: OpenProcess and GetExitCodeProcess. The tests that ask stand sh
// scripts in for programs, which don't run on Windows anyway.
#[cfg(test)]
pub fn alive(_: u32) -> bool {
    false
}
