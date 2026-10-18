//! What a tab's programs use. 3b reads it through libproc; until then every
//! reading is unknown, which shows no figure and never sleeps a tab on a
//! guess.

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

// Whether a process is there. A zombie still counts until 3b reads its
// status through libproc.
#[cfg(test)]
pub fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    i32::try_from(pid).is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0)
}
