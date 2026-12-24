//! The WinRust version a panel shows.

fn parts(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().trim_start_matches('v').split('.');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

/// The newer of what the updater recorded in `version.txt` and the release this build belongs to. The file is only written by the
/// updater: an installer run by hand puts newer programs in and leaves it behind, and a panel that trusted it would keep showing the
/// old version.
pub fn shown(recorded: Option<&str>, release: &str) -> String {
    let release = release.trim().trim_start_matches('v');
    match recorded.map(|r| r.trim().trim_start_matches('v')).filter(|r| !r.is_empty()) {
        Some(r) if parts(r) > parts(release) => r.to_string(),
        _ => release.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::shown;

    #[test]
    fn a_stale_file_does_not_hide_a_newer_build() {
        assert_eq!(shown(Some("v0.8.50\n"), "0.8.53"), "0.8.53");
    }

    #[test]
    fn a_newer_recorded_version_wins() {
        assert_eq!(shown(Some("v0.8.60"), "0.8.53"), "0.8.60");
        assert_eq!(shown(Some("0.9.0"), "0.8.53"), "0.9.0");
    }

    #[test]
    fn no_or_unreadable_file_shows_the_release() {
        assert_eq!(shown(None, "0.8.53"), "0.8.53");
        assert_eq!(shown(Some(""), "0.8.53"), "0.8.53");
        assert_eq!(shown(Some("garbage"), "0.8.53"), "0.8.53");
    }

    #[test]
    fn numbers_compare_as_numbers() {
        assert_eq!(shown(Some("0.8.9"), "0.8.10"), "0.8.10");
    }
}
