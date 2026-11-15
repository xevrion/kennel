use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Shell,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Shell];

    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Shell => "shell",
        }
    }

    pub fn mark(self) -> &'static str {
        match self {
            // Common monospace fonts (JetBrains Mono among them) have ⊛ but
            // none of the ✳ ✻ asterisks, which fall back to an unrelated font.
            Provider::Claude => "⊛",
            Provider::Codex => "◇",
            Provider::Shell => "$",
        }
    }

    pub fn next(self) -> Provider {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap();
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Provider {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap();
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}
