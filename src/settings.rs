//! Persistent desktop settings. Command-line arguments still win for the current run.

use anyhow::{Context, Result};
use openchromecast::config::Cli;
use serde::{Deserialize, Serialize};

const MAX_NAME_CHARS: usize = 64;

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    friendly_name: Option<String>,
}

/// Use the saved name only when the command line did not choose one.
pub fn apply_saved_name(cli: &mut Cli) {
    if cli.friendly_name.is_some() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path()) else {
        return;
    };
    let Ok(settings) = serde_json::from_str::<Settings>(&text) else {
        return;
    };
    cli.friendly_name = settings.friendly_name.and_then(|name| clean_name(&name));
}

/// Save a name and return its normalized form. Empty input restores the computer name.
pub fn save_name(name: &str) -> Result<Option<String>> {
    let name = clean_name(name);
    let path = path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let settings = Settings {
        friendly_name: name.clone(),
    };
    let data = serde_json::to_vec_pretty(&settings)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, data)
        .with_context(|| format!("failed to write {}", temporary.display()))?;
    std::fs::rename(temporary, &path)
        .with_context(|| format!("failed to replace {}", path.display()))?;
    Ok(name)
}

fn path() -> std::path::PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("openchromecast")
        .join("settings.json")
}

fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    // Keep the mDNS instance label reasonably short without cutting a UTF-8 codepoint in half.
    Some(name.chars().take(MAX_NAME_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_name_means_the_platform_default() {
        assert_eq!(clean_name(" 	 "), None);
    }

    #[test]
    fn a_name_is_trimmed_without_breaking_unicode() {
        assert_eq!(clean_name("  客厅 📺  "), Some("客厅 📺".to_string()));
        assert_eq!(
            clean_name(&"é".repeat(100)).map(|n| n.chars().count()),
            Some(64)
        );
    }
}
