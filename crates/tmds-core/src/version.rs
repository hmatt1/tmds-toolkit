//! Which version this is, for people: so that a report of a mistake can name it (`docs/studio/downloads.md`).

use std::sync::OnceLock;

/// "0.1.0 (1a2b3c4)": the number, and the commit that it was built from. Whoever publishes it says that while it is built (`TMDS_COMMIT`); without that it is
/// "0.1.0 (own build)". The website says something else in its place: which version of the site it is, by its contents (`tmds-app`'s `site.rs`).
#[must_use]
pub fn version() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| text(env!("CARGO_PKG_VERSION"), option_env!("TMDS_COMMIT")))
}

fn text(number: &str, commit: Option<&str>) -> String {
    let from = commit.filter(|c| !c.is_empty()).unwrap_or("own build");
    format!("{number} ({from})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_what_it_was_built_from() {
        assert_eq!(text("0.1.0", Some("1a2b3c4")), "0.1.0 (1a2b3c4)");
        for none in [None, Some("")] {
            assert_eq!(text("0.1.0", none), "0.1.0 (own build)");
        }
        assert!(version().starts_with(env!("CARGO_PKG_VERSION")));
    }
}
