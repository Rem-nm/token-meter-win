use super::*;
use anyhow::Context;
use std::{
    fs,
    io::BufWriter,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub fn save_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let dir = path.parent().context("missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut w = BufWriter::new(tmp.as_file_mut());
    serde_json::to_writer(&mut w, value)?;
    w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

const PARSER_VERSION: u32 = 5;

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    mtime_ns: u128,
    size: u64,
    provider: Provider,
    #[serde(default)]
    parser_version: u32,
    #[serde(default)]
    compatibility: bool,
    rows: Vec<Bucket>,
}
fn stamp(path: &Path) -> Result<(u128, u64)> {
    let meta = path.metadata()?;
    Ok((
        meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos(),
        meta.len(),
    ))
}
#[derive(Default, Serialize, Deserialize)]
struct Destination {
    sent: Vec<Bucket>,
    pending: BTreeSet<Key>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlatformHit {
    pub provider: Provider,
    pub display_name: String,
    pub files: usize,
    pub buckets: usize,
    pub roots: Vec<String>,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub rows: Vec<Bucket>,
    pub platforms: Vec<PlatformHit>,
    pub discovered: BTreeMap<Provider, usize>,
    pub roots: Vec<RootHit>,
    pub skipped: Vec<String>,
    pub parsed_engine_providers: usize,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    files: BTreeMap<PathBuf, Snapshot>,
    #[serde(default)]
    merged: Option<Vec<Bucket>>,
    #[serde(default)]
    sources: engine::Sources,
    #[serde(default)]
    engine_cache: engine::EngineCache,
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    incomplete: bool,
    #[serde(default)]
    extra_dirs: Vec<PathBuf>,
    destinations: BTreeMap<String, Destination>,
}
impl State {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_reader(std::io::BufReader::new(
            fs::File::open(path)?,
        ))?)
    }
    pub fn totals(&self) -> Result<Vec<Bucket>> {
        if let Some(rows) = &self.merged {
            return Ok(rows.clone());
        }
        let mut totals = Totals::new();

        for file in self.files.values() {
            for row in &file.rows {
                totals
                    .entry(row.key.clone())
                    .or_default()
                    .add(&row.counts)?;
            }
        }
        Ok(buckets(totals))
    }
    pub fn scan(&mut self, home: &Path, appdata: &Path, full: bool) -> Result<Vec<Bucket>> {
        self.scan_with_env(home, appdata, &EnvDirs::from_env(), full)
    }

    pub fn scan_with_env(
        &mut self,
        home: &Path,
        appdata: &Path,
        env: &EnvDirs,
        full: bool,
    ) -> Result<Vec<Bucket>> {
        Ok(self.scan_inner(home, appdata, env, &[], full, true)?.rows)
    }

    pub fn scan_resilient(
        &mut self,
        home: &Path,
        appdata: &Path,
        env: &EnvDirs,
        extra: &[PathBuf],
        full: bool,
    ) -> Result<ScanReport> {
        self.scan_inner(home, appdata, env, extra, full, false)
    }

    fn scan_inner(
        &mut self,
        home: &Path,
        appdata: &Path,
        env: &EnvDirs,
        extra: &[PathBuf],
        full: bool,
        strict: bool,
    ) -> Result<ScanReport> {
        let discovery = discover_with_diagnostics(home, appdata, env, extra)?;
        let mut next = BTreeMap::new();
        let mut skipped: Vec<_> = discovery
            .failed_prefixes
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let mut failed = BTreeSet::new();
        for (path, provider) in &discovery.files {
            let read = || -> Result<Snapshot> {
                let (mtime_ns, size) = stamp(path)?;
                if let Some(old) = self.files.get(path).filter(|s| {
                    !full
                        && s.parser_version == PARSER_VERSION
                        && s.provider == *provider
                        && (s.mtime_ns, s.size) == (mtime_ns, size)
                }) {
                    return Ok(old.clone());
                }
                let (rows, compatibility) = collect::parse_compatible(path, provider.clone())?;
                ensure!(
                    !rows.is_empty() || !self.files.get(path).is_some_and(|s| !s.rows.is_empty()),
                    "日志暂时无法解析"
                );
                ensure!(stamp(path)? == (mtime_ns, size), "日志正在写入，请稍后重试");
                Ok(Snapshot {
                    mtime_ns,
                    size,
                    compatibility,
                    provider: provider.clone(),
                    parser_version: PARSER_VERSION,
                    rows,
                })
            };
            match read() {
                Ok(snapshot) => {
                    next.insert(path.clone(), snapshot);
                }
                Err(e) if strict => return Err(e),
                Err(_) => {
                    skipped.push(path.display().to_string());
                    failed.insert(provider.clone());
                }
            }
        }
        let mut engine = engine::scan(home, env, extra, &discovery, &self.engine_cache, full)?;
        for (provider, paths) in &engine.sources {
            for path in paths {
                if std::fs::File::open(path).is_err() && !path.is_dir() {
                    failed.insert(provider.clone());
                }
            }
        }
        // An omitted path is only a deletion when the filesystem confirms it.
        for (provider, paths) in &self.sources {
            for path in paths {
                // Removing a root in Settings deliberately retires its sources.
                if self.extra_dirs.iter().any(|d| path.starts_with(d))
                    && !extra.iter().any(|d| path.starts_with(d))
                {
                    continue;
                }
                if discovery
                    .failed_prefixes
                    .iter()
                    .any(|p| path.starts_with(p))
                    || (!engine
                        .sources
                        .get(provider)
                        .is_some_and(|s| s.contains(path))
                        && !matches!(path.try_exists(), Ok(false))
                        && !discovery.files.keys().any(|p| {
                            collect::transcript_base_key(p) == collect::transcript_base_key(path)
                        }))
                {
                    failed.insert(provider.clone());
                }
            }
        }
        for (path, snap) in &self.files {
            if discovery
                .failed_prefixes
                .iter()
                .any(|p| path.starts_with(p))
            {
                failed.insert(snap.provider.clone());
            }
        }
        failed.extend(engine.failed);
        let mut totals = Totals::new();

        let mut claimed = BTreeSet::new();
        // Tokscale identifies Claude and Codex files by stem. Preserve the v2
        // session ID on the wire and give standard roots first claim on copies.
        let supplemental = |path: &Path| {
            extra.iter().any(|dir| path.starts_with(dir))
                || path.components().any(|part| {
                    part.as_os_str()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("openai.codex")
                })
        };
        let mut ordered: Vec<_> = next.iter().collect();
        ordered.sort_by_key(|(path, _)| supplemental(path));
        for (path, snap) in ordered {
            let ids: BTreeSet<_> = snap
                .rows
                .iter()
                .flat_map(|r| r.counts.session_ids.iter().cloned())
                .collect();
            if ids.is_empty() {
                continue;
            }
            let key = |id: String| (snap.provider.clone(), id);
            let mut upstream = None;
            if matches!(snap.provider.id(), "codex" | "claude_code") {
                let base = collect::transcript_base_key(path);
                if let Some(stem) = base.file_stem().and_then(|s| s.to_str()) {
                    upstream = engine.sessions.remove(&key(stem.to_owned()));
                }
            }
            if ids.len() == 1 && upstream.is_none() {
                upstream = engine.sessions.remove(&key(ids.first().unwrap().clone()));
            }
            let covered_by_tokscale = !snap.compatibility
                && matches!(snap.provider.id(), "codex" | "claude_code")
                && engine
                    .tokscale_covered
                    .contains(&(snap.provider.clone(), collect::transcript_base_key(path)));
            if (supplemental(path) || snap.provider == Provider::Antigravity)
                && ids.iter().all(|id| claimed.contains(&key(id.clone())))
            {
                continue;
            }
            claimed.extend(ids.iter().cloned().map(key));
            if let Some(session) = upstream.filter(|_| !snap.compatibility && ids.len() == 1) {
                for (k, mut c) in session {
                    c.session_ids.clone_from(&ids);
                    totals.entry(k).or_default().add(&c)?;
                }
            } else if covered_by_tokscale {
                // Tokscale intentionally deduplicated or skipped this rollout (e.g.
                // forked-child parent history replay or archived duplicate). Do not
                // re-inject naive collect.rs totals.
            } else {
                for row in &snap.rows {
                    totals
                        .entry(row.key.clone())
                        .or_default()
                        .add(&row.counts)?;
                }
            }
        }
        for session in engine.sessions.into_values() {
            for (key, counts) in session {
                totals.entry(key).or_default().add(&counts)?;
            }
        }
        let previous = self.totals()?;
        // Skip vanished-key retention during a parser schema upgrade so fixed dedup
        // rules cleanly retire previously over-counted buckets.
        if self.schema_version == PARSER_VERSION {
            for row in &previous {
                let p = &row.key.provider;
                if !totals.contains_key(&row.key)
                    && self.sources.get(p).is_some_and(|old| {
                        !old.is_empty()
                            && engine
                                .sources
                                .get(p)
                                .is_some_and(|current| old.is_subset(current))
                    })
                {
                    failed.insert(p.clone());
                }
            }
        }
        // Upstream parsing can silently skip unreadable databases. Retain the
        // previous complete provider, including sessions shared across sources.
        for p in &failed {
            if previous.iter().any(|r| r.key.provider == *p) {
                totals.retain(|k, _| k.provider != *p);
                next.retain(|_, s| s.provider != *p);
                for (path, s) in &self.files {
                    if s.provider == *p {
                        next.insert(path.clone(), s.clone());
                    }
                }
                if let Some(paths) = self.sources.get(p) {
                    engine.sources.insert(p.clone(), paths.clone());
                }
                if let Some(cached) = self.engine_cache.providers.get(p) {
                    engine.cache.providers.insert(p.clone(), cached.clone());
                } else {
                    engine.cache.providers.remove(p);
                }
            }
        }
        if skipped.is_empty() {
            skipped.extend(failed.iter().map(Provider::display_name));
        }
        ensure!(!strict || skipped.is_empty(), "扫描未完成");
        for row in previous {
            if failed.contains(&row.key.provider) {
                totals.insert(row.key, row.counts);
            }
        }
        let rows = buckets(totals);
        let mut discovered: BTreeMap<_, _> = engine
            .sources
            .iter()
            .map(|(p, paths)| (p.clone(), paths.len()))
            .collect();
        for row in &rows {
            discovered.entry(row.key.provider.clone()).or_default();
        }
        let platforms = discovered
            .iter()
            .map(|(p, &files)| PlatformHit {
                provider: p.clone(),
                display_name: p.display_name(),
                files,
                buckets: rows.iter().filter(|row| row.key.provider == *p).count(),
                roots: engine
                    .roots
                    .iter()
                    .filter(|root| root.provider == *p)
                    .map(|root| root.path.clone())
                    .collect(),
            })
            .collect();
        self.incomplete = !skipped.is_empty();
        self.extra_dirs = extra.to_vec();
        self.files = next;
        self.sources = engine.sources;
        self.engine_cache = engine.cache;
        self.schema_version = PARSER_VERSION;
        self.merged = Some(rows.clone());
        Ok(ScanReport {
            rows,
            platforms,
            discovered,
            roots: engine.roots,
            skipped,
            parsed_engine_providers: engine.parsed_providers,
        })
    }

    /// The journal covers every unacknowledged key, including partial uploads.
    /// Always rebuild its values from the latest scan, even after a deletion.
    pub fn upload(
        &mut self,
        path: &Path,
        server: &str,
        env: &str,
        full: bool,
        mut post: impl FnMut(Vec<u8>, usize) -> Result<()>,
    ) -> Result<usize> {
        ensure!(valid_name(env), "无效环境名");
        let dest = format!("{}\n{}", endpoint(server)?, env);
        let mut rows = self.totals()?;
        let journal = self.destinations.entry(dest.clone()).or_default();
        let mut old: BTreeMap<_, _> = journal.sent.iter().map(|b| (&b.key, &b.counts)).collect();
        let mut pending = journal.pending.clone();
        let mut changes = Totals::new();
        for b in &rows {
            let prev = old.remove(&b.key);
            if pending.remove(&b.key) || full || prev != Some(&b.counts) {
                changes.insert(b.key.clone(), b.counts.clone());
            }
        }
        if self.incomplete {
            // Defer all tombstones until a complete scan. Keep both acknowledged
            // values and keys whose previous HTTP acknowledgement was lost.
            rows.extend(old.into_iter().map(|(key, counts)| Bucket {
                key: key.clone(),
                counts: counts.clone(),
            }));
        } else {
            for k in old.into_keys().chain(pending.iter()) {
                changes.insert(k.clone(), Counts::default());
            }
            pending.clear();
        }
        let changed = buckets(changes);
        let bodies = batches(env, &changed)?;
        journal
            .pending
            .extend(changed.iter().map(|b| b.key.clone()));
        save_json(path, self)?;
        for (bytes, n) in bodies {
            post(bytes, n)?;
        }
        if !changed.is_empty() {
            let journal = self.destinations.get_mut(&dest).unwrap();
            journal.sent = rows;
            journal.pending = pending;
            save_json(path, self)?;
        }
        Ok(changed.len())
    }
}
