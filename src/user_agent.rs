//! User-agent handling.
//!
//! The CLI exposes named presets (`firefox`, `chrome`, `safari`, `edge`,
//! `curl`); library consumers can use [`resolve_user_agent`] to accept the same
//! notation, or pass a literal user-agent string directly.

/// Common user-agent presets selectable by name.
pub const UA_PRESETS: &[(&str, &str)] = &[
    (
        "firefox",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:125.0) Gecko/20100101 Firefox/125.0",
    ),
    (
        "chrome",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36",
    ),
    (
        "safari",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_4) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15",
    ),
    (
        "edge",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36 Edg/124.0.0.0",
    ),
    ("curl", "curl/8.5.0"),
];

/// Return the available user-agent presets as `(name, user_agent)` pairs.
pub fn user_agent_presets() -> &'static [(&'static str, &'static str)] {
    UA_PRESETS
}

/// Resolve a user-agent specifier to a full user-agent string.
///
/// Recognized named presets (case-insensitive) are `firefox`, `chrome`,
/// `safari`, `edge`, and `curl`. Any other value is treated as a literal
/// user-agent string.
pub fn resolve_user_agent(spec: &str) -> String {
    let lower = spec.trim().to_lowercase();
    for (name, ua) in UA_PRESETS {
        if *name == lower {
            return ua.to_string();
        }
    }
    spec.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_named_preset() {
        assert_eq!(resolve_user_agent("firefox"), UA_PRESETS[0].1);
        assert_eq!(resolve_user_agent("Chrome"), UA_PRESETS[1].1);
    }

    #[test]
    fn test_resolve_literal_string() {
        let custom = "MyBot/1.0 (+https://example.com/bot)";
        assert_eq!(resolve_user_agent(custom), custom);
    }

    #[test]
    fn test_presets_listed() {
        let names: Vec<&str> = user_agent_presets().iter().map(|(n, _)| *n).collect();
        assert!(names.contains(&"firefox"));
        assert!(names.contains(&"curl"));
    }
}
