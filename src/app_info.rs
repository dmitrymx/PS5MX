//! Публичные ссылки и идентификатор для GitHub API.
pub const GITHUB_REPO: &str = "dmitrymx/PS5MX";

pub fn repo_url() -> &'static str {
    "https://github.com/dmitrymx/PS5MX"
}

pub fn releases_url() -> &'static str {
    "https://github.com/dmitrymx/PS5MX/releases"
}

pub fn user_agent() -> String {
    format!("PS5MX/{}", env!("CARGO_PKG_VERSION"))
}