use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use http::StatusCode;
use servo::{ServoDelegate, WebResourceLoad, WebResourceResponse};
use url::Url;

pub const DEFAULT_BLOCKLIST: &str = include_str!("../assets/blocklist.txt");

pub struct AdBlockList {
    domains: HashSet<String>,
}

impl AdBlockList {
    pub fn parse(text: &str) -> Self {
        let domains = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                line.trim_start_matches("||")
                    .trim_start_matches("*.")
                    .trim_end_matches('^')
                    .trim_end_matches('/')
                    .to_lowercase()
            })
            .filter(|line| !line.is_empty())
            .collect();
        Self { domains }
    }

    pub fn load() -> Self {
        let mut list = Self::parse(DEFAULT_BLOCKLIST);
        if let Some(path) = user_blocklist_path() {
            match std::fs::read_to_string(&path) {
                Ok(text) => list.merge(Self::parse(&text)),
                Err(_) => log::debug!("aucune liste utilisateur dans {path:?}, liste par défaut"),
            }
        }
        list
    }

    fn merge(&mut self, other: Self) {
        self.domains.extend(other.domains);
    }

    pub fn len(&self) -> usize {
        self.domains.len()
    }

    pub fn is_blocked(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.to_lowercase();
        let mut candidate: &str = host.as_str();
        loop {
            if self.domains.contains(candidate) {
                return true;
            }
            match candidate.find('.') {
                Some(i) => candidate = &candidate[i + 1..],
                None => return false,
            }
        }
    }
}

fn user_blocklist_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SERVO_NAV_BLOCKLIST") {
        return Some(PathBuf::from(path));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("servo-nav").join("blocklist.txt"))
}

pub struct AdBlockDelegate {
    pub list: AdBlockList,
    /// Requêtes interceptées depuis le lancement, affichées par l'interface.
    pub counter: Rc<Cell<u64>>,
}

impl ServoDelegate for AdBlockDelegate {
    fn load_web_resource(&self, load: WebResourceLoad) {
        let url = match Url::parse(&load.request.url.to_string()) {
            Ok(url) => url,
            Err(_) => return,
        };
        if self.list.is_blocked(&url) {
            self.counter.set(self.counter.get().saturating_add(1));
            log::debug!("requête bloquée : {url}");
            let response = WebResourceResponse::new(url).status_code(StatusCode::FORBIDDEN);
            load.intercept(response).finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_exact_and_subdomains() {
        let list = AdBlockList::parse("# comment\ndoubleclick.net\n||ads.example.com^\n");
        assert!(list.is_blocked(&Url::parse("https://doubleclick.net/x.js").unwrap()));
        assert!(list.is_blocked(&Url::parse("https://pagead2.doubleclick.net/x").unwrap()));
        assert!(list.is_blocked(&Url::parse("https://ads.example.com/a").unwrap()));
        assert!(!list.is_blocked(&Url::parse("https://example.com/").unwrap()));
        assert!(!list.is_blocked(&Url::parse("https://notdoubleclick.net/").unwrap()));
    }
}
