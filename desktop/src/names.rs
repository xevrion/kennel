//! The names people read for what a tab runs: Claude, OpenCode, goose.
//! Stored data keeps the keys ("claude", "opencode"), and an agent you
//! named yourself is shown as you wrote it.

use kennel::agents::brand;
use kennel::provider::Provider;
use kennel::state::TabSpec;

// What a tab runs.
pub fn program(spec: &TabSpec) -> &str {
    match &spec.agent {
        Some(name) => agent(name),
        None => spec.provider.name(),
    }
}

// A program kept by its key: a built-in's ("claude") or an agent's name,
// which is a preset's key ("opencode") until you rename it.
pub fn agent(key: &str) -> &str {
    match Provider::ALL.into_iter().find(|p| p.label() == key) {
        Some(provider) => provider.name(),
        None => brand(key).map_or(key, |b| b.short),
    }
}

#[cfg(test)]
mod tests {
    use super::agent;

    #[test]
    fn keys_read_as_their_products_and_your_names_as_you_wrote_them() {
        assert_eq!(agent("claude"), "Claude");
        assert_eq!(agent("shell"), "Shell");
        assert_eq!(agent("opencode"), "OpenCode");
        assert_eq!(agent("goose"), "goose");
        assert_eq!(agent("my agent"), "my agent");
        assert_eq!(agent("OpenCode"), "OpenCode");
    }
}
