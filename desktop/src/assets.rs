//! The page the window shows: three files carried inside the executable and served over a custom
//! `app://` address, so the window never loads anything from the network and never needs a web
//! server. Also the rule for which addresses the window may navigate to (only its own).

/// What the page may load: its own files and nothing else. No remote scripts, styles, images or
/// connections, no framing, no forms.
pub const CSP: &str =
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
                       base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const INDEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/assets/index.html"));
const APP_JS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/assets/app.js"));
const STYLES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/assets/styles.css"));

/// The file for a request path: content type and bytes.
pub fn route(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX)),
        "/app.js" => Some(("text/javascript; charset=utf-8", APP_JS)),
        "/styles.css" => Some(("text/css; charset=utf-8", STYLES)),
        _ => None,
    }
}

/// Where the window starts. On Windows, WebView2 serves a custom scheme as
/// `http://<name>.localhost`, so both spellings of the host are the app's own.
pub const START_URL: &str = "app://localhost/index.html";

/// Only the app's own address may be shown in the window; everything else is refused.
pub fn navigation_allowed(url: &str) -> bool {
    [
        "app://localhost/",
        "http://app.localhost/",
        "https://app.localhost/",
    ]
    .iter()
    .any(|prefix| url == &prefix[..prefix.len() - 1] || url.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_files_are_served_with_their_types() {
        assert_eq!(route("/").unwrap().0, "text/html; charset=utf-8");
        assert_eq!(route("/index.html").unwrap().0, "text/html; charset=utf-8");
        assert_eq!(
            route("/app.js").unwrap().0,
            "text/javascript; charset=utf-8"
        );
        assert_eq!(route("/styles.css").unwrap().0, "text/css; charset=utf-8");
    }

    #[test]
    fn nothing_else_is_served() {
        for path in [
            "",
            "/x",
            "/../Cargo.toml",
            "/app.js/",
            "/index.html?x=1",
            "\\app.js",
            "/APP.JS",
        ] {
            assert!(route(path).is_none(), "{path:?} was served");
        }
    }

    #[test]
    fn only_the_apps_own_address_is_navigable() {
        for ok in [
            "app://localhost/index.html",
            "app://localhost/",
            "app://localhost",
            "http://app.localhost/index.html",
            "https://app.localhost/",
        ] {
            assert!(navigation_allowed(ok), "{ok}");
        }
        for bad in [
            "https://example.org/",
            "http://app.localhost.evil.example/",
            "app://localhost.evil.example/",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "about:blank",
            "http://localhost/",
            "",
        ] {
            assert!(!navigation_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn the_policy_allows_no_remote_source() {
        for forbidden in ["http:", "https:", "*", "unsafe-inline", "unsafe-eval"] {
            assert!(!CSP.contains(forbidden), "{forbidden}");
        }
        assert!(CSP.contains("default-src 'none'"));
        assert!(CSP.contains("script-src 'self'"));
    }
}
