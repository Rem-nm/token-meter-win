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

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    mtime_ns: u128,
    size: u64,
    provider: Provider,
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
        let mut next = BTreeMap::new();
        for (path, provider) in discover(home, appdata)? {
            let (mtime_ns, size) = stamp(&path)?;
            if let Some(old) = self
                .files
                .get(&path)
                .filter(|s| !full && (s.mtime_ns, s.size, s.provider) == (mtime_ns, size, provider))
            {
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
                    rows,
                },
            );
        }
        let old = std::mem::replace(&mut self.files, next);
        self.totals().inspect_err(|_| self.files = old)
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
