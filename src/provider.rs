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

    // The key it is stored and asked for by: tabs.json, why --json and the
    // doorbell read it, so it never changes. Text people read uses `name`.
    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Shell => "shell",
        }
    }

    // The name people read: tab rows, notifications, toasts.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
            Provider::Shell => "Shell",
        }
    }

    // The product's whole name, where it is introduced: Settings › Agents.
    pub fn full_name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex CLI",
            Provider::Shell => "Shell",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_for_reading_and_labels_stay_the_stored_keys() {
        let labels = Provider::ALL.map(Provider::label);
        assert_eq!(labels, ["claude", "codex", "shell"]);
        assert_eq!(
            Provider::ALL.map(Provider::name),
            ["Claude", "Codex", "Shell"]
        );
        let full = Provider::ALL.map(Provider::full_name);
        assert_eq!(full, ["Claude Code", "Codex CLI", "Shell"]);
        for provider in Provider::ALL {
            let stored = serde_json::to_string(&provider).unwrap();
            assert_eq!(stored, format!("\"{}\"", provider.label()));
        }
    }
}
