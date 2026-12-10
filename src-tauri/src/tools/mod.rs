//! SEO tools beyond rank tracking: keyword research, backlink analysis and
//! monitoring of the user's own backlinks.

pub mod audit;
pub mod backlinks;
pub mod dfs;
pub mod gsc;
pub mod indexnow;
pub mod internal;
pub mod keywords;
pub mod monitor;
pub mod onpage;
pub mod pages;
pub mod pagespeed;
pub mod prospects;
pub mod suggest;
pub mod intel;
pub mod tech;

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .build()
        .expect("http client")
}
