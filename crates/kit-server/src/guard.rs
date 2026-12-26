//! Abuse guards that sit in front of or beside authentication:
//!
//! * [`AuthGuard`]: per client address limiter for failed authentications (brute force and
//!   unauthenticated floods, which the per-token rate limit cannot see);
//! * [`StreamLimits`]: caps on concurrent SSE streams (total and per token);
//! * [`origin_allowed`] / [`host_allowed`]: Origin and Host validation (DNS-rebinding defence,
//!   required by the MCP streamable HTTP transport security guidance).

use axum::http::HeaderMap;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const WINDOW_MS: i64 = 60_000;
/// Entries kept before stale ones are swept (bounds memory under an address-spraying flood).
const MAX_TRACKED: usize = 10_000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Per token, per tier fixed window budgets (see [`crate::options::TierBudgets`]).
#[derive(Debug)]
pub struct TierLimiter {
    budgets: crate::options::TierBudgets,
    seen: Mutex<HashMap<(i64, u8), (i64, u32)>>,
}

impl TierLimiter {
    /// A limiter with the given budgets.
    pub fn new(budgets: crate::options::TierBudgets) -> Self {
        Self {
            budgets,
            seen: Mutex::new(HashMap::new()),
        }
    }

    fn charge(
        &self,
        token: i64,
        group: u8,
        budget: Option<crate::options::Budget>,
        now: i64,
    ) -> Result<(), u64> {
        let Some(b) = budget else {
            return Ok(());
        };
        let mut seen = lock(&self.seen);
        if seen.len() >= MAX_TRACKED {
            seen.retain(|_, (start, _)| now - *start < 60_000);
        }
        let e = seen.entry((token, group)).or_insert((now, 0));
        if now - e.0 >= b.window_ms {
            *e = (now, 0);
        }
        if e.1 >= b.limit {
            return Err(u64::try_from((b.window_ms - (now - e.0) + 999) / 1000)
                .unwrap_or(1)
                .max(1));
        }
        e.1 += 1;
        Ok(())
    }

    /// Charge one call of `tier`; `Err(retry_after_seconds)` when the budget of its group is used up.
    pub fn check(&self, token: i64, tier: kit_registry::Tier, now: i64) -> Result<(), u64> {
        use kit_registry::Tier;
        let (group, budget) = match tier {
            Tier::Read => (0, self.budgets.read),
            Tier::Draft => (1, self.budgets.draft),
            Tier::Prepare | Tier::Commit => (2, self.budgets.prepare_commit),
            Tier::Admin | Tier::External => (3, self.budgets.admin),
        };
        self.charge(token, group, budget, now)
    }

    /// Charge one export.
    pub fn check_export(&self, token: i64, now: i64) -> Result<(), u64> {
        self.charge(token, 4, self.budgets.export, now)
    }
}

/// Fixed-window counter of failed authentications per client address.
#[derive(Debug)]
pub struct AuthGuard {
    limit: u32,
    seen: Mutex<HashMap<IpAddr, (i64, u32)>>,
}

impl AuthGuard {
    /// Block an address after `limit` failures inside one minute (0 disables the guard).
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            seen: Mutex::new(HashMap::new()),
        }
    }

    /// `Err(retry_after_seconds)` while `ip` is blocked.
    pub fn check(&self, ip: IpAddr, now: i64) -> Result<(), u64> {
        if self.limit == 0 {
            return Ok(());
        }
        let seen = lock(&self.seen);
        match seen.get(&ip) {
            Some(&(start, fails)) if fails >= self.limit && now - start < WINDOW_MS => {
                Err(u64::try_from((WINDOW_MS - (now - start) + 999) / 1000).unwrap_or(60))
            }
            _ => Ok(()),
        }
    }

    /// Count one failed authentication.
    pub fn record_failure(&self, ip: IpAddr, now: i64) {
        if self.limit == 0 {
            return;
        }
        let mut seen = lock(&self.seen);
        if seen.len() >= MAX_TRACKED {
            seen.retain(|_, (start, _)| now - *start < WINDOW_MS);
            if seen.len() >= MAX_TRACKED {
                seen.clear();
            }
        }
        let e = seen.entry(ip).or_insert((now, 0));
        if now - e.0 >= WINDOW_MS {
            *e = (now, 0);
        }
        e.1 = e.1.saturating_add(1);
    }
}

/// Which client a request comes from: the TCP peer, or, when the peer is a local reverse
/// proxy (`tailscale serve`, nginx on the same host), the last `X-Forwarded-For` hop it added.
pub fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap) -> IpAddr {
    let peer = peer.unwrap_or(IpAddr::from([0, 0, 0, 0]));
    if peer.is_loopback()
        && let Some(hop) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        return hop;
    }
    peer
}

/// Concurrent SSE stream accounting.
#[derive(Debug)]
pub struct StreamLimits {
    max_total: usize,
    max_per_token: usize,
    open: Mutex<HashMap<i64, usize>>,
}

/// Held while a stream is open; releases its slot on drop.
#[derive(Debug)]
pub struct StreamPermit {
    limits: Arc<StreamLimits>,
    token_id: i64,
}

impl StreamLimits {
    /// New accounting with the given caps.
    pub fn new(max_total: usize, max_per_token: usize) -> Arc<Self> {
        Arc::new(Self {
            max_total,
            max_per_token,
            open: Mutex::new(HashMap::new()),
        })
    }

    /// Take a slot for `token_id`, or `None` when a cap is reached.
    pub fn acquire(self: &Arc<Self>, token_id: i64) -> Option<StreamPermit> {
        let mut open = lock(&self.open);
        let total: usize = open.values().sum();
        let mine = open.get(&token_id).copied().unwrap_or(0);
        if total >= self.max_total || mine >= self.max_per_token {
            return None;
        }
        open.insert(token_id, mine + 1);
        Some(StreamPermit {
            limits: self.clone(),
            token_id,
        })
    }

    /// Streams currently open.
    pub fn open_count(&self) -> usize {
        lock(&self.open).values().sum()
    }
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        let mut open = lock(&self.limits.open);
        if let Some(n) = open.get_mut(&self.token_id) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.token_id);
            }
        }
    }
}

/// `host[:port]` of an `Origin` value (`https://garden.ts.net` gives `garden.ts.net`).
fn origin_authority(origin: &str) -> Option<&str> {
    let (scheme, rest) = origin.split_once("://")?;
    if scheme.is_empty() || rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return None;
    }
    Some(rest)
}

/// Whether a request carrying `origin` may use a same-origin-only endpoint: the origin is the
/// server itself (its authority equals the `Host` header, so a DNS-rebound page on another name
/// is refused) or is listed in `allowed` (the CORS list).
pub fn origin_allowed(origin: &str, host: Option<&str>, allowed: &[String]) -> bool {
    if allowed
        .iter()
        .any(|a| a.trim().trim_end_matches('/').eq_ignore_ascii_case(origin))
    {
        return true;
    }
    match (origin_authority(origin), host) {
        (Some(o), Some(h)) => o.eq_ignore_ascii_case(h.trim()),
        _ => false,
    }
}

/// The names a browser uses for this machine itself; what an empty allow-list means.
const LOOPBACK_HOSTS: &[&str] = &["127.0.0.1", "localhost", "[::1]", "::1"];

/// Whether `host` (the `Host` header) is in the allow-list. An empty list means loopback only (`127.0.0.1`,
/// `localhost`, `[::1]`, any port; and a request with no Host at all, which a browser never sends): a server that
/// is reachable under another name needs that name in the list, and `serve` refuses to listen on a non-loopback
/// address without one.
pub fn host_allowed(host: Option<&str>, allowed: &[String]) -> bool {
    let allowed: Vec<&str> = allowed
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .collect();
    if allowed.is_empty() {
        let Some(host) = host.map(str::trim) else {
            return true;
        };
        let bare = host
            .rsplit_once(':')
            .filter(|(h, p)| {
                p.bytes().all(|b| b.is_ascii_digit())
                    && !h.is_empty()
                    && (!h.contains(':') || h.ends_with(']'))
            })
            .map_or(host, |(h, _)| h);
        return LOOPBACK_HOSTS.iter().any(|a| a.eq_ignore_ascii_case(bare));
    }
    let Some(host) = host.map(str::trim) else {
        return false;
    };
    let bare = host
        .rsplit_once(':')
        .filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    allowed
        .iter()
        .any(|a| a.eq_ignore_ascii_case(host) || a.eq_ignore_ascii_case(bare))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn auth_guard_blocks_after_the_limit_and_recovers() {
        let g = AuthGuard::new(3);
        let a = ip("100.64.0.1");
        for _ in 0..3 {
            assert!(g.check(a, 1_000).is_ok());
            g.record_failure(a, 1_000);
        }
        assert_eq!(g.check(a, 1_000), Err(60));
        assert!(
            g.check(ip("100.64.0.2"), 1_000).is_ok(),
            "other clients unaffected"
        );
        assert!(g.check(a, 1_000 + WINDOW_MS - 1).is_err());
        assert!(g.check(a, 1_000 + WINDOW_MS).is_ok(), "window over");
        g.record_failure(a, 1_000 + WINDOW_MS);
        assert!(g.check(a, 1_000 + WINDOW_MS).is_ok(), "counter restarted");
        assert!(AuthGuard::new(0).check(a, 0).is_ok());
    }

    #[test]
    fn auth_guard_memory_is_bounded() {
        let g = AuthGuard::new(5);
        for i in 0..10_500_u32 {
            g.record_failure(IpAddr::from(i.to_be_bytes()), 5);
        }
        assert!(lock(&g.seen).len() <= MAX_TRACKED);
    }

    #[test]
    fn client_ip_trusts_forwarded_for_only_from_loopback() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "9.9.9.9, 100.64.0.7".parse().unwrap());
        assert_eq!(client_ip(Some(ip("127.0.0.1")), &h), ip("100.64.0.7"));
        assert_eq!(
            client_ip(Some(ip("100.64.0.9")), &h),
            ip("100.64.0.9"),
            "spoof ignored"
        );
        assert_eq!(
            client_ip(Some(ip("127.0.0.1")), &HeaderMap::new()),
            ip("127.0.0.1")
        );
        h.insert("x-forwarded-for", "garbage".parse().unwrap());
        assert_eq!(client_ip(Some(ip("::1")), &h), ip("::1"));
    }

    #[test]
    fn stream_limits_cap_total_and_per_token_and_release_on_drop() {
        let l = StreamLimits::new(3, 2);
        let a1 = l.acquire(1).unwrap();
        let _a2 = l.acquire(1).unwrap();
        assert!(l.acquire(1).is_none(), "per token cap");
        let _b = l.acquire(2).unwrap();
        assert!(l.acquire(3).is_none(), "total cap");
        drop(a1);
        assert_eq!(l.open_count(), 2);
        assert!(l.acquire(3).is_some());
    }

    #[test]
    fn origin_rules() {
        let none: Vec<String> = vec![];
        assert!(origin_allowed(
            "https://garden.ts.net",
            Some("garden.ts.net"),
            &none
        ));
        assert!(origin_allowed(
            "http://127.0.0.1:3160",
            Some("127.0.0.1:3160"),
            &none
        ));
        assert!(!origin_allowed(
            "http://evil.example",
            Some("127.0.0.1:3160"),
            &none
        ));
        assert!(
            !origin_allowed("http://evil.example", Some("evil.example:81"), &none),
            "port differs"
        );
        assert!(!origin_allowed("null", Some("null"), &none));
        assert!(!origin_allowed(
            "https://garden.ts.net/x",
            Some("garden.ts.net/x"),
            &none
        ));
        assert!(!origin_allowed("https://garden.ts.net", None, &none));
        let listed = vec!["https://app.example/".to_owned()];
        assert!(origin_allowed(
            "https://app.example",
            Some("other"),
            &listed
        ));
    }

    #[test]
    fn host_allow_list() {
        let none: Vec<String> = vec![];
        assert!(host_allowed(None, &none));
        assert!(host_allowed(Some("127.0.0.1:3160"), &none));
        assert!(host_allowed(Some("localhost"), &none));
        assert!(host_allowed(Some("[::1]:3160"), &none));
        assert!(!host_allowed(Some("evil.example"), &none));
        assert!(!host_allowed(Some("127.0.0.1.evil.example:80"), &none));
        let list = vec!["Garden.ts.net".to_owned(), "127.0.0.1:3160".to_owned()];
        assert!(host_allowed(Some("garden.ts.net"), &list));
        assert!(host_allowed(Some("garden.ts.net:443"), &list));
        assert!(host_allowed(Some("127.0.0.1:3160"), &list));
        assert!(!host_allowed(Some("127.0.0.1:9999"), &list));
        assert!(!host_allowed(Some("evil.example"), &list));
        assert!(!host_allowed(None, &list));
    }
}
