//! Local accounting, independent of the desktop runtime.
mod pricing;
pub use pricing::refresh_prices;
mod collect;
mod engine;
mod provider;
pub use provider::Provider;
mod remote;
mod state;
mod summary;
pub use collect::{
    discover, discover_with_diagnostics, discover_with_extra, parse, watch_roots, Discovery,
    EnvDirs, RootHit,
};
pub use remote::{batches, endpoint, live_rate, live_rate_from, Remote, MAX_BATCH, MAX_BODY};
pub use state::{save_json, PlatformHit, ScanReport, State};
pub use summary::{default_rate, summary};

use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s != "all" && s.trim() == s && s.chars().count() <= 256 && printable(s)
}
fn printable(s: &str) -> bool {
    s.chars().all(|c| c==' ' || (!c.is_control() && !c.is_whitespace() &&
        !matches!(c,'\u{ad}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub provider: Provider,
    pub bucket_hour: String,
    pub model: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Counts {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning_output: u64,
    pub other_output: u64,
    pub requests: u64,
    pub session_ids: BTreeSet<String>,
}
impl Counts {
    fn fields(&self) -> [u64; 5] {
        [
            self.uncached_input,
            self.cache_read,
            self.cache_write,
            self.reasoning_output,
            self.other_output,
        ]
    }
    fn tokens(&self) -> u128 {
        self.fields().into_iter().map(u128::from).sum()
    }
    fn add(&mut self, other: &Self) -> Result<()> {
        for (out, n) in [
            &mut self.uncached_input,
            &mut self.cache_read,
            &mut self.cache_write,
            &mut self.reasoning_output,
            &mut self.other_output,
            &mut self.requests,
        ]
        .into_iter()
        .zip(other.fields().into_iter().chain([other.requests]))
        {
            *out = out.saturating_add(n);
            ensure!(*out <= i64::MAX as u64, "计数超出服务器范围");
        }
        self.session_ids.extend(other.session_ids.iter().cloned());
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bucket {
    #[serde(flatten)]
    pub key: Key,
    #[serde(flatten)]
    pub counts: Counts,
}
type Totals = BTreeMap<Key, Counts>;
fn buckets(totals: Totals) -> Vec<Bucket> {
    totals
        .into_iter()
        .map(|(key, counts)| Bucket { key, counts })
        .collect()
}
