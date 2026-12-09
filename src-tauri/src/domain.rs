//! URL / domain helpers used to match search results against tracked sites.

use url::Url;

/// Normalizes user input like "https://www.Example.com/path" to "example.com".
pub fn normalize_domain(input: &str) -> String {
    let s = input.trim().to_lowercase();
    let with_scheme = if s.contains("://") { s.clone() } else { format!("http://{s}") };
    let host = Url::parse(&with_scheme)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or(s);
    host.trim_start_matches("www.").trim_end_matches('.').to_string()
}

/// Host of a result URL, without "www.".
pub fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .map(|h| h.trim_start_matches("www.").to_string())
        .unwrap_or_default()
}

/// True when `host` is `domain` or one of its subdomains.
pub fn host_matches(host: &str, domain: &str) -> bool {
    if domain.is_empty() {
        return false;
    }
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Unwraps search-engine redirect links into the real target URL.
/// Handles Google "/url?q=" links and Bing "ck/a?...&u=a1<base64>" links.
pub fn unwrap_redirect(raw: &str) -> String {
    let Ok(u) = Url::parse(raw) else { return raw.to_string() };
    let host = u.host_str().unwrap_or("").to_lowercase();
    if host.contains("google.") && u.path() == "/url" {
        for (k, v) in u.query_pairs() {
            if k == "q" || k == "url" {
                return v.into_owned();
            }
        }
    }
    if host.ends_with("bing.com") && u.path().starts_with("/ck/") {
        for (k, v) in u.query_pairs() {
            if k == "u" {
                let v = v.into_owned();
                let b64 = v.strip_prefix("a1").unwrap_or(&v);
                use base64::Engine;
                let padded = {
                    let mut s = b64.replace('-', "+").replace('_', "/");
                    while s.len() % 4 != 0 {
                        s.push('=');
                    }
                    s
                };
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(padded) {
                    if let Ok(s) = String::from_utf8(bytes) {
                        if s.starts_with("http") {
                            return s;
                        }
                    }
                }
            }
        }
    }
    raw.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(normalize_domain("https://www.Asdsad.com/x?y"), "asdsad.com");
        assert_eq!(normalize_domain("www.asdsad.com"), "asdsad.com");
        assert_eq!(normalize_domain("blog.asdsad.com"), "blog.asdsad.com");
    }

    #[test]
    fn matches_subdomains() {
        assert!(host_matches("asdsad.com", "asdsad.com"));
        assert!(host_matches("blog.asdsad.com", "asdsad.com"));
        assert!(!host_matches("notasdsad.com", "asdsad.com"));
    }

    #[test]
    fn unwraps_google_and_bing() {
        assert_eq!(
            unwrap_redirect("https://www.google.com/url?q=https://a.com/b&sa=U"),
            "https://a.com/b"
        );
        // "https://example.com/" base64url = aHR0cHM6Ly9leGFtcGxlLmNvbS8
        assert_eq!(
            unwrap_redirect("https://www.bing.com/ck/a?!&&p=x&u=a1aHR0cHM6Ly9leGFtcGxlLmNvbS8&ntb=1"),
            "https://example.com/"
        );
    }
}
