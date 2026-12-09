//! Technical checks: redirect chains (incl. http/https and www variants) and a
//! robots.txt tester that follows Google's matching rules.

use std::time::{Duration, Instant};

use serde::Serialize;
use url::Url;

#[derive(Serialize, Debug, Clone)]
pub struct Hop {
    pub url: String,
    pub status: u16,
    pub ms: u64,
    pub location: Option<String>,
}

#[derive(Serialize, Debug, Clone)]
pub struct Chain {
    pub start: String,
    pub hops: Vec<Hop>,
    pub final_url: String,
    pub final_status: u16,
    pub error: Option<String>,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .build()
        .expect("client")
}

pub async fn chain(start: &str) -> Chain {
    let http = client();
    let mut hops = vec![];
    let mut cur = start.to_string();
    for _ in 0..10 {
        let t = Instant::now();
        match http.get(&cur).send().await {
            Err(e) => return Chain { start: start.into(), hops, final_url: cur, final_status: 0, error: Some(e.to_string()) },
            Ok(r) => {
                let status = r.status().as_u16();
                let loc = r
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|l| Url::parse(&cur).ok()?.join(l).ok())
                    .map(|u| u.to_string());
                hops.push(Hop { url: cur.clone(), status, ms: t.elapsed().as_millis() as u64, location: loc.clone() });
                match (status, loc) {
                    (300..=399, Some(next)) => cur = next,
                    _ => return Chain { start: start.into(), hops, final_url: cur, final_status: status, error: None },
                }
            }
        }
    }
    Chain { start: start.into(), final_url: cur, final_status: 0, hops, error: Some("10'dan fazla yönlendirme (döngü?)".into()) }
}

/// The four http/https × www/non-www entry points of a domain.
pub fn variants(domain: &str) -> Vec<String> {
    let bare = domain.trim().trim_start_matches("www.").trim_end_matches('/');
    vec![format!("http://{bare}/"), format!("http://www.{bare}/"), format!("https://{bare}/"), format!("https://www.{bare}/")]
}

// ---------- robots.txt ----------

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    allow: bool,
    pattern: String,
}

#[derive(Debug, Default)]
struct Group {
    agents: Vec<String>,
    rules: Vec<Rule>,
}

fn parse(robots: &str) -> Vec<Group> {
    let mut groups: Vec<Group> = vec![];
    let mut last_was_agent = false;
    for raw in robots.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
        match k.as_str() {
            "user-agent" => {
                if !last_was_agent || groups.is_empty() {
                    groups.push(Group::default());
                }
                groups.last_mut().unwrap().agents.push(v.to_lowercase());
                last_was_agent = true;
            }
            "allow" | "disallow" => {
                last_was_agent = false;
                if let Some(g) = groups.last_mut() {
                    if !(k == "disallow" && v.is_empty()) {
                        g.rules.push(Rule { allow: k == "allow", pattern: v });
                    }
                }
            }
            _ => last_was_agent = false,
        }
    }
    groups
}

/// Google-style pattern match: `*` any sequence, `$` end anchor, prefix match otherwise.
fn matches(pattern: &str, path: &str) -> bool {
    let anchored = pattern.ends_with('$');
    let pat = if anchored { &pattern[..pattern.len() - 1] } else { pattern };
    let parts: Vec<&str> = pat.split('*').collect();
    let mut pos = 0usize;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            if !path.starts_with(part) {
                return false;
            }
            pos = part.len();
            continue;
        }
        if i == parts.len() - 1 && anchored {
            return path.len() >= pos + part.len() && path.ends_with(part);
        }
        match path[pos..].find(part) {
            Some(j) => pos += j + part.len(),
            None => return false,
        }
    }
    !anchored || pos == path.len() || pat.ends_with('*')
}

#[derive(Serialize, Debug, PartialEq)]
pub struct RobotsVerdict {
    pub allowed: bool,
    /// The deciding rule, e.g. "Disallow: /admin".
    pub rule: Option<String>,
    /// Which user-agent group was used ("*" if the specific one is absent).
    pub group: String,
}

pub fn check(robots: &str, agent: &str, path: &str) -> RobotsVerdict {
    let groups = parse(robots);
    let a = agent.to_lowercase();
    let specific = groups.iter().filter(|g| g.agents.iter().any(|x| x != "*" && a.contains(x.as_str()))).collect::<Vec<_>>();
    let (chosen, name): (Vec<&Group>, String) = if !specific.is_empty() {
        (specific, agent.to_string())
    } else {
        (groups.iter().filter(|g| g.agents.iter().any(|x| x == "*")).collect(), "*".into())
    };
    // Longest matching rule wins; on a tie, Allow wins.
    let mut best: Option<&Rule> = None;
    for g in chosen {
        for r in &g.rules {
            if matches(&r.pattern, path) {
                let better = match best {
                    None => true,
                    Some(b) => r.pattern.len() > b.pattern.len() || (r.pattern.len() == b.pattern.len() && r.allow && !b.allow),
                };
                if better {
                    best = Some(r);
                }
            }
        }
    }
    RobotsVerdict {
        allowed: best.map_or(true, |r| r.allow),
        rule: best.map(|r| format!("{}: {}", if r.allow { "Allow" } else { "Disallow" }, r.pattern)),
        group: name,
    }
}

pub fn sitemaps(robots: &str) -> Vec<String> {
    robots
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            l.to_lowercase().starts_with("sitemap:").then(|| l[8..].trim().to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: &str = "User-agent: *\nDisallow: /admin\nDisallow: /*.pdf$\nAllow: /admin/public\n\nUser-agent: Googlebot\nUser-agent: Bingbot\nDisallow: /tmp/\nAllow: /tmp/ok\nSitemap: https://a.com/sitemap.xml\n";

    #[test]
    fn robots_rules() {
        assert!(!check(R, "Mozilla", "/admin/x").allowed);
        assert!(check(R, "Mozilla", "/admin/public/x").allowed);
        assert!(!check(R, "Mozilla", "/files/a.pdf").allowed);
        assert!(check(R, "Mozilla", "/files/a.pdf?x=1").allowed);
        // Googlebot has its own group, so the * rules don't apply to it.
        let g = check(R, "Googlebot", "/admin/x");
        assert!(g.allowed && g.group == "Googlebot");
        assert!(!check(R, "Googlebot", "/tmp/a").allowed);
        assert_eq!(check(R, "Googlebot", "/tmp/ok/1").rule.as_deref(), Some("Allow: /tmp/ok"));
        assert_eq!(sitemaps(R), vec!["https://a.com/sitemap.xml"]);
        assert!(check("User-agent: *\nDisallow:\n", "x", "/a").allowed);
    }

    #[test]
    fn wildcard() {
        assert!(matches("/*/edit", "/post/1/edit"));
        assert!(matches("/a*", "/abc"));
        assert!(!matches("/a$", "/ab"));
        assert!(matches("/a$", "/a"));
        assert!(matches("*", "/x"));
    }

    #[test]
    fn variant_list() {
        assert_eq!(variants("www.a.com")[0], "http://a.com/");
        assert_eq!(variants("a.com").len(), 4);
    }
}
