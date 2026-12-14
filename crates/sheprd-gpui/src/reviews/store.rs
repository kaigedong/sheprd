//! Per-service caches of review insights: one [`ServiceState`] per enabled
//! review service, each keyed by the chat's pull requests, with a bounded
//! TTL and error backoff.

use crate::reviews::InsightsKey;
use sheprd_review::{Capabilities, ChatInsights, ReviewsConfig, ServiceConfig};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// How long cached insights remain fresh before re-fetching.
pub(super) const REFRESH_INTERVAL: Duration = Duration::from_secs(180);
/// Minimum cooldown after a failed fetch so offline/unauthenticated users do
/// not trigger tight retry loops.
pub(super) const ERROR_BACKOFF: Duration = Duration::from_secs(60);
/// Maximum distinct repository/PR keys retained in memory per service.
const MAX_CACHE: usize = 32;

pub(super) struct CachedEntry {
    pub(super) insights: ChatInsights,
    pub(super) fetched_at: Instant,
}

/// One enabled review service: its settings, sign-in state, what it
/// offers, and its cache.
pub(crate) struct ServiceState {
    pub(crate) config: ServiceConfig,
    pub(super) entries: HashMap<InsightsKey, CachedEntry>,
    pub(super) in_flight: HashSet<InsightsKey>,
    // Refresh while polling discards the pending response and schedules a
    // fresh read, without launching concurrent requests on repeated clicks.
    refresh_pending: HashSet<InsightsKey>,
    pub(super) triggering: HashSet<InsightsKey>,
    pub(super) failed_at: HashMap<InsightsKey, Instant>,
    pub(super) signed_in: Option<bool>,
    pub(super) probing_auth: bool,
    /// From the last fetch's `tools/list`; `None` until one finished.
    pub(super) capabilities: Option<Capabilities>,
    /// The saved sign-in was granted without a scope the reads need, which
    /// only signing in again fixes.
    pub(super) needs_sign_in: bool,
}

impl ServiceState {
    fn new(config: ServiceConfig) -> Self {
        Self {
            config,
            entries: HashMap::new(),
            in_flight: HashSet::new(),
            refresh_pending: HashSet::new(),
            triggering: HashSet::new(),
            failed_at: HashMap::new(),
            signed_in: None,
            probing_auth: false,
            capabilities: None,
            needs_sign_in: false,
        }
    }

    pub(crate) fn is_signed_in(&self) -> bool {
        self.signed_in.unwrap_or(false)
    }

    /// Whether the Review button may ask this service: signed in, and not
    /// known to lack the review tools.
    pub(crate) fn can_review(&self) -> bool {
        self.is_signed_in() && self.capabilities.as_ref().is_none_or(|c| c.reviews)
    }

    /// Whether the last read of `key` failed and has not succeeded since.
    pub(crate) fn read_failed(&self, key: &InsightsKey) -> bool {
        self.failed_at.contains_key(key)
    }

    pub(crate) fn get(&self, key: &InsightsKey) -> Option<&ChatInsights> {
        if !self.is_signed_in()
            || self.read_failed(key)
            || self.in_flight.contains(key)
            || self.needs_fetch(key, Instant::now())
        {
            return None;
        }
        self.entries.get(key).map(|entry| &entry.insights)
    }

    pub(crate) fn is_triggering(&self, key: &InsightsKey) -> bool {
        self.triggering.contains(key)
    }

    pub(super) fn needs_fetch(&self, key: &InsightsKey, now: Instant) -> bool {
        if self.in_flight.contains(key) {
            return false;
        }
        if let Some(failed) = self.failed_at.get(key)
            && now.duration_since(*failed) < ERROR_BACKOFF
        {
            return false;
        }
        match self.entries.get(key) {
            // A partial read retries on the error cadence, not the fresh one.
            Some(entry) if entry.insights.incomplete => {
                now.duration_since(entry.fetched_at) >= ERROR_BACKOFF
            }
            Some(entry) => now.duration_since(entry.fetched_at) >= REFRESH_INTERVAL,
            None => true,
        }
    }

    /// Applies a finished fetch, returning whether the rail changed.
    pub(super) fn finish_fetch(
        &mut self,
        key: InsightsKey,
        result: sheprd_review::Result<(ChatInsights, Capabilities)>,
    ) -> bool {
        self.in_flight.remove(&key);
        if self.refresh_pending.remove(&key) {
            return true;
        }
        if result.is_err() {
            self.entries.remove(&key);
        }
        match result {
            Ok((insights, capabilities)) => {
                self.failed_at.remove(&key);
                self.needs_sign_in = false;
                self.capabilities = Some(capabilities);
                self.insert(key, insights);
                true
            }
            Err(sheprd_review::Error::NotSignedIn) => {
                self.signed_in = Some(false);
                true
            }
            // Another sign-in replaced this one meanwhile: check it again.
            Err(sheprd_review::Error::CredentialChanged) => {
                self.signed_in = None;
                true
            }
            Err(sheprd_review::Error::InsufficientScope) => {
                self.failed_at.insert(key, Instant::now());
                // Refused again, nothing on screen changes.
                !std::mem::replace(&mut self.needs_sign_in, true)
            }
            Err(error) => {
                tracing::debug!(
                    category = "reviews",
                    service = %self.config.id,
                    repo = %key.repository(),
                    %error,
                    "Review service insights fetch failed"
                );
                self.failed_at.insert(key, Instant::now());
                true
            }
        }
    }

    pub(super) fn insert(&mut self, key: InsightsKey, insights: ChatInsights) {
        if self.entries.len() >= MAX_CACHE
            && !self.entries.contains_key(&key)
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.fetched_at)
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(
            key,
            CachedEntry {
                insights,
                fetched_at: Instant::now(),
            },
        );
    }

    /// Forgets `key` so the next poll fetches it again.
    pub(super) fn forget(&mut self, key: &InsightsKey) {
        if self.in_flight.contains(key) {
            self.refresh_pending.insert(key.clone());
        }
        self.entries.remove(key);
        self.failed_at.remove(key);
    }
}

/// Window-level caches and background coordination for every enabled
/// review service.
#[derive(Default)]
pub(crate) struct ReviewStore {
    services: Vec<ServiceState>,
    revision: u64,
    /// Bumped by [`Self::invalidate`]; background work started under an
    /// older generation drops its result, so a sign-out or settings change
    /// is never undone by a request that was already running.
    generation: u64,
}

impl ReviewStore {
    /// Monotonically increasing counter bumped whenever insights or auth
    /// change, so the Luau chat rail invalidates its cached tree.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether work started at `generation` may still change the store.
    pub(super) fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    /// The enabled services, in Settings order.
    pub(crate) fn services(&self) -> &[ServiceState] {
        &self.services
    }

    pub(super) fn service_mut(&mut self, id: &str) -> Option<&mut ServiceState> {
        self.services.iter_mut().find(|s| s.config.id == id)
    }

    pub(super) fn services_mut(&mut self) -> &mut [ServiceState] {
        &mut self.services
    }

    /// Whether any enabled service is signed in.
    pub(crate) fn is_signed_in(&self) -> bool {
        self.services.iter().any(ServiceState::is_signed_in)
    }

    /// Whether a review request is in flight on any service for `key`.
    pub(crate) fn is_triggering(&self, key: &InsightsKey) -> bool {
        self.services.iter().any(|s| s.is_triggering(key))
    }

    /// Follows `config`: keeps the enabled services in order, and starts
    /// over (as a sign-in change does) when they differ from the last ones.
    pub(crate) fn sync(&mut self, config: &ReviewsConfig) {
        let wanted: Vec<&ServiceConfig> = config.enabled().collect();
        let same = wanted.len() == self.services.len()
            && wanted
                .iter()
                .zip(&self.services)
                .all(|(want, have)| **want == have.config);
        if same {
            return;
        }
        self.services = wanted.into_iter().cloned().map(ServiceState::new).collect();
        self.revision = self.revision.wrapping_add(1);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Clears cached insights and forces a fresh credential check.
    pub(crate) fn invalidate(&mut self) {
        let configs = self
            .services
            .drain(..)
            .map(|s| s.config)
            .collect::<Vec<_>>();
        self.services = configs.into_iter().map(ServiceState::new).collect();
        self.revision = self.revision.wrapping_add(1);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Seeds insights deterministically for headless tests and fixtures.
    #[cfg(test)]
    pub(crate) fn seed(
        &mut self,
        service: ServiceConfig,
        key: InsightsKey,
        insights: ChatInsights,
    ) {
        if self.service_mut(&service.id).is_none() {
            self.services.push(ServiceState::new(service.clone()));
        }
        if let Some(state) = self.service_mut(&service.id) {
            state.signed_in = Some(true);
            state.insert(key, insights);
        }
        self.bump();
    }
}
