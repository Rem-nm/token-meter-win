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

const PARSER_VERSION: u32 = 3;

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    mtime_ns: u128,
    size: u64,
    provider: Provider,
    #[serde(default)]
    parser_version: u32,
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

#[derive(Debug, Default)]
pub struct ScanReport {
    pub rows: Vec<Bucket>,
    pub discovered: BTreeMap<Provider, usize>,
    pub roots: Vec<RootHit>,
    pub skipped: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    files: BTreeMap<PathBuf, Snapshot>,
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
        let mut next = BTreeMap::new();
        for (path, provider) in discover_with_extra(home, appdata, env, &[])? {
            let (mtime_ns, size) = stamp(&path)?;
            if let Some(old) = self.files.get(&path).filter(|s| {
                !full
                    && s.parser_version == PARSER_VERSION
                    && (s.mtime_ns, s.size, s.provider) == (mtime_ns, size, provider)
            }) {
                next.insert(path, old.clone());
                continue;
            }
            let rows = parse(&path, provider)?;
            ensure!(
                stamp(&path)? == (mtime_ns, size),
                "日志正在写入，请稍后重试"
            );
            next.insert(
                path,
                Snapshot {
                    mtime_ns,
                    size,
                    provider,
                    parser_version: PARSER_VERSION,
                    rows,
                },
            );
        }
        let old = std::mem::replace(&mut self.files, next);
        self.totals().inspect_err(|_| self.files = old)
    }

    /// Per-file resilient scan: if a single file or directory is locked, mid-write,
    /// or temporarily inaccessible (e.g. disconnected WSL UNC path), keep prior snapshots
    /// instead of emitting false zero-deletions or blocking healthy files.
    pub fn scan_resilient(
        &mut self,
        home: &Path,
        appdata: &Path,
        env: &EnvDirs,
        extra_codex: &[PathBuf],
        full: bool,
    ) -> Result<ScanReport> {
        let mut next = BTreeMap::new();
        let mut discovered = BTreeMap::new();
        let mut skipped = vec![];
        let discovery = discover_with_diagnostics(home, appdata, env, extra_codex)?;
        let preserve_prev = |old_files: &BTreeMap<PathBuf, Snapshot>,
                             next: &mut BTreeMap<PathBuf, Snapshot>,
                             path: &Path,
                             provider: Provider| {
            if let Some(old) = old_files.get(path) {
                next.insert(path.to_path_buf(), old.clone());
                return;
            }
            if matches!(provider, Provider::Codex | Provider::ClaudeCode) {
                let base = collect::transcript_base_key(path);
                if let Some((sib_path, sib_snap)) = old_files.iter().find(|(p, s)| {
                    s.provider == provider && collect::transcript_base_key(p) == base
                }) {
                    next.insert(sib_path.clone(), sib_snap.clone());
                }
            }
        };
        for (path, provider) in &discovery.files {
            *discovered.entry(*provider).or_insert(0) += 1;
            let Ok((mtime_ns, size)) = stamp(path) else {
                preserve_prev(&self.files, &mut next, path, *provider);
                skipped.push(
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("unknown")
                        .to_owned(),
                );
                continue;
            };
            if let Some(old) = self.files.get(path).filter(|s| {
                !full
                    && s.parser_version == PARSER_VERSION
                    && (s.mtime_ns, s.size, s.provider) == (mtime_ns, size, *provider)
            }) {
                next.insert(path.clone(), old.clone());
                continue;
            }
            let parsed = parse(path, *provider).and_then(|rows| {
                ensure!(
                    stamp(path)? == (mtime_ns, size),
                    "日志正在写入，请稍后重试"
                );
                Ok(rows)
            });
            match parsed {
                Ok(rows) => {
                    next.insert(
                        path.clone(),
                        Snapshot {
                            mtime_ns,
                            size,
                            provider: *provider,
                            parser_version: PARSER_VERSION,
                            rows,
                        },
                    );
                }
                Err(_) => {
                    preserve_prev(&self.files, &mut next, path, *provider);
                    skipped.push(
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("unknown")
                            .to_owned(),
                    );
                }
            }
        }
        // Retain prior snapshots under directories that failed traversal/access so
        // transient mount/permission issues never send zero-replacement deletions.
        if !discovery.failed_prefixes.is_empty() {
            for (old_path, old_snap) in &self.files {
                if !next.contains_key(old_path)
                    && discovery
                        .failed_prefixes
                        .iter()
                        .any(|prefix| old_path.starts_with(prefix))
                {
                    next.insert(old_path.clone(), old_snap.clone());
                    skipped.push(
                        old_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("unknown")
                            .to_owned(),
                    );
                }
            }
        }
        let old = std::mem::replace(&mut self.files, next);
        let rows = self.totals().inspect_err(|_| self.files = old)?;
        Ok(ScanReport {
            rows,
            discovered,
            roots: discovery.roots,
            skipped,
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
        let rows = self.totals()?;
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
        for k in old.into_keys().chain(pending.iter()) {
            changes.insert(k.clone(), Counts::default());
        }
        let changed = buckets(changes);
        let bodies = batches(env, &changed)?;
        journal.pending = changed.iter().map(|b| b.key.clone()).collect();
        save_json(path, self)?;
        for (bytes, n) in bodies {
            post(bytes, n)?;
        }
        if !changed.is_empty() {
            let journal = self.destinations.get_mut(&dest).unwrap();
            journal.sent = rows;
            journal.pending.clear();
            save_json(path, self)?;
        }
        Ok(changed.len())
    }
}
