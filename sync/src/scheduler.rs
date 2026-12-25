//! Adaptive foreground/background sync scheduler with per-peer exponential
//! backoff and debounced network-change triggers.
//!
//! Designed for mobile battery/Doze friendliness:
//! - Never boots transport when `active_shares == 0`.
//! - Pauses periodic sweeps and pings when app is backgrounded (`paused = true`).
//! - Debounces OS Wi-Fi <-> cellular network-change bursts instead of calling
//!   `endpoint.network_change()` every 6-second offline tick.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerConfig {
    pub foreground_sweep_ms: u64,
    pub dirty_flush_ms: u64,
    pub network_change_debounce_ms: u64,
    pub peer_backoff_base_ms: u64,
    pub peer_backoff_max_ms: u64,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            foreground_sweep_ms: 90_000,
            dirty_flush_ms: 5_000,
            network_change_debounce_ms: 2_000,
            peer_backoff_base_ms: 3_000,
            peer_backoff_max_ms: 120_000,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct PeerBackoff {
    consecutive_failures: u32,
    next_retry_at_ms: u64,
}

impl PeerBackoff {
    pub fn is_due(&self, now_ms: u64) -> bool {
        now_ms >= self.next_retry_at_ms
    }

    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.next_retry_at_ms = 0;
    }

    pub fn record_failure(&mut self, now_ms: u64, cfg: &SchedulerConfig) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let shift = self.consecutive_failures.saturating_sub(1).min(8);
        let delay = cfg
            .peer_backoff_base_ms
            .saturating_mul(1u64 << shift)
            .min(cfg.peer_backoff_max_ms);
        self.next_retry_at_ms = now_ms.saturating_add(delay);
    }
}

#[derive(Debug, Clone)]
pub struct SchedulerState {
    pub cfg: SchedulerConfig,
    paused: bool,
    active_shares: usize,
    last_sweep_ms: u64,
    last_network_reset_ms: u64,
    peers: HashMap<String, PeerBackoff>,
}

impl SchedulerState {
    pub fn new(cfg: SchedulerConfig) -> Self {
        Self {
            cfg,
            paused: false,
            active_shares: 0,
            last_sweep_ms: 0,
            last_network_reset_ms: 0,
            peers: HashMap::new(),
        }
    }

    pub fn set_active_shares(&mut self, count: usize) {
        self.active_shares = count;
    }

    pub fn should_boot_transport(&self) -> bool {
        self.active_shares > 0
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
        self.last_sweep_ms = 0;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn should_run_sweep(&self, now_ms: u64) -> bool {
        !self.paused
            && self.active_shares > 0
            && now_ms.saturating_sub(self.last_sweep_ms) >= self.cfg.foreground_sweep_ms
    }

    pub fn mark_sweep_ran(&mut self, now_ms: u64) {
        self.last_sweep_ms = now_ms;
    }

    pub fn allow_network_reset(&mut self, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.last_network_reset_ms) < self.cfg.network_change_debounce_ms {
            return false;
        }
        self.last_network_reset_ms = now_ms;
        true
    }

    pub fn peer_is_due(&self, peer_id: &str, now_ms: u64) -> bool {
        !self.paused
            && self
                .peers
                .get(peer_id)
                .map(|b| b.is_due(now_ms))
                .unwrap_or(true)
    }

    pub fn record_peer_success(&mut self, peer_id: &str) {
        self.peers
            .entry(peer_id.to_string())
            .or_default()
            .record_success();
    }

    pub fn record_peer_failure(&mut self, peer_id: &str, now_ms: u64) {
        self.peers
            .entry(peer_id.to_string())
            .or_default()
            .record_failure(now_ms, &self.cfg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_scheduler_skips_sweeps_and_exponential_backoff_caps() {
        let cfg = SchedulerConfig::default();
        let mut s = SchedulerState::new(cfg.clone());
        assert!(!s.should_boot_transport());
        s.set_active_shares(2);
        assert!(s.should_boot_transport());
        assert!(s.should_run_sweep(cfg.foreground_sweep_ms));
        s.pause();
        assert!(!s.should_run_sweep(cfg.foreground_sweep_ms * 10));
        s.resume();
        assert!(s.should_run_sweep(cfg.foreground_sweep_ms * 10));

        for _ in 0..20 {
            s.record_peer_failure("peer-1", 1000);
        }
        assert!(!s.peer_is_due("peer-1", 1000 + cfg.peer_backoff_max_ms - 1));
        assert!(s.peer_is_due("peer-1", 1000 + cfg.peer_backoff_max_ms));
        s.record_peer_success("peer-1");
        assert!(s.peer_is_due("peer-1", 1000));
    }
}
