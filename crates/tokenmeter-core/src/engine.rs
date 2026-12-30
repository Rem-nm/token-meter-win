//! Tokscale returns session messages, not filenames. Keep source inventory separate
//! from session ownership so overlapping roots cannot multiply usage.
use super::*;
use chrono::DateTime;
use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tokscale_core::{self as tok, ClientId, LocalParseOptions, ScannerSettings};

pub(crate) type Sources = BTreeMap<Provider, BTreeSet<PathBuf>>;
pub(crate) type Sessions = BTreeMap<(Provider, String), Totals>;

const ENGINE_CACHE_VERSION: u32 = 2;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct CachedProvider {
    pub stamps: BTreeMap<PathBuf, (u128, u64)>,
    pub sessions: BTreeMap<String, Vec<Bucket>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct EngineCache {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub providers: BTreeMap<Provider, CachedProvider>,
}

pub(crate) struct Engine {
    pub sources: Sources,
    pub sessions: Sessions,
    pub roots: Vec<RootHit>,
    pub failed: BTreeSet<Provider>,
    pub cache: EngineCache,
    pub tokscale_covered: BTreeSet<(Provider, PathBuf)>,
    #[allow(dead_code)]
    pub parsed_providers: usize,
}

fn file_stamp(path: &Path) -> Option<(u128, u64)> {
    let meta = path.metadata().ok()?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((mtime.as_nanos(), meta.len()))
}

fn is_sqlite_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "db" | "sqlite" | "sqlite3" | "vscdb"
        )
    })
}

fn stamp_paths(paths: &BTreeSet<PathBuf>) -> (BTreeMap<PathBuf, (u128, u64)>, bool) {
    let mut stamps = BTreeMap::new();
    let mut had_error = false;
    for path in paths {
        if path.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    let child = entry.path();
                    if let Some(st) = file_stamp(&child) {
                        stamps.insert(child, st);
                    }
                }
            } else {
                had_error = true;
            }
            continue;
        }
        match file_stamp(path) {
            Some(st) => {
                stamps.insert(path.clone(), st);
            }
            None => {
                had_error = true;
            }
        }
        if is_sqlite_path(path) {
            let mut raw = path.as_os_str().to_os_string();
            raw.push("-wal");
            let wal = PathBuf::from(raw);
            if let Some(st) = file_stamp(&wal) {
                stamps.insert(wal, st);
            }
            let mut raw = path.as_os_str().to_os_string();
            raw.push("-shm");
            let shm = PathBuf::from(raw);
            if let Some(st) = file_stamp(&shm) {
                stamps.insert(shm, st);
            }
        }
    }
    (stamps, had_error)
}

fn record(
    sessions: &mut Sessions,
    client: &str,
    session: &str,
    model: &str,
    timestamp: i64,
    tokens: [i64; 5],
    requests: i32,
) -> Result<()> {
    let Some(time) = DateTime::from_timestamp_millis(timestamp) else {
        return Ok(());
    };
    let provider = Provider::new(client);
    let model = model.trim();
    let mut row = collect::event(
        provider.clone(),
        time,
        session,
        if valid_name(model) { model } else { "unknown" },
        tokens.map(|v| v.max(0) as u64),
    );
    if row.key.bucket_hour.as_str() < "2020"
        || row.key.bucket_hour.len() != 20
        || row.counts.tokens() == 0
    {
        return Ok(());
    }
    row.counts.requests = requests.max(0) as u64;
    sessions
        .entry((provider, session.trim().to_owned()))
        .or_default()
        .entry(row.key)
        .or_default()
        .add(&row.counts)
}

fn inventory(scan: &tok::ScanResult) -> Sources {
    let mut sources = Sources::new();
    let mut add = |client: &str, path: &Path| {
        sources
            .entry(Provider::new(client))
            .or_default()
            .insert(path.to_owned());
    };
    for (client, path) in scan.all_files() {
        add(client.as_str(), &path);
    }
    // The scanner's all_files() excludes its dedicated DB and sidecar fields.
    for (id, file) in [
        ("copilot", &scan.copilot_desktop_db),
        ("copilot", &scan.copilot_session_store_db),
        ("synthetic", &scan.synthetic_db),
        ("kilo", &scan.kilo_db),
        ("hermes", &scan.hermes_db),
        ("goose", &scan.goose_db),
        ("zed", &scan.zed_db),
        ("kiro", &scan.kiro_db),
        ("zcode", &scan.zcode_db),
        ("cherrystudio", &scan.cherrystudio_db),
    ] {
        if let Some(path) = file {
            add(id, path);
        }
    }
    for (id, paths) in [
        ("opencode", &scan.opencode_dbs),
        ("openclaw", &scan.openclaw_dbs),
        ("copilot", &scan.copilot_session_state_files),
        ("copilot", &scan.copilot_vscode_sessions),
        ("micode", &scan.micode_dbs),
        ("devin-cli", &scan.devin_dbs),
        ("devin-cli", &scan.devin_session_logs),
        ("devin-cli", &scan.devin_session_metas),
        ("bb", &scan.bb_dbs),
        ("qoder", &scan.qoder_migration_dbs),
        ("antigravity", &scan.antigravity_cli_transcripts),
        ("antigravity", &scan.antigravity_extension_transcripts),
    ] {
        for path in paths {
            add(id, path);
        }
    }
    for db in &scan.crush_dbs {
        add("crush", &db.db_path);
    }
    sources
}

pub(crate) fn scan(
    home: &Path,
    env: &EnvDirs,
    extra: &[PathBuf],
    native: &Discovery,
    prev_cache: &EngineCache,
    full: bool,
) -> Result<Engine> {
    let home = home.to_string_lossy().into_owned();
    let mut settings = ScannerSettings::default();
    let mut clients = vec!["synthetic".to_owned()];
    let mut provider_to_clients: BTreeMap<Provider, Vec<String>> = BTreeMap::new();
    provider_to_clients
        .entry(Provider::new("synthetic"))
        .or_default()
        .push("synthetic".to_owned());
    let mut roots = native.roots.clone();
    let mut failed = BTreeSet::new();
    for client in ClientId::iter() {
        let id = client.as_str();
        clients.push(id.to_owned());
        let provider = Provider::new(id);
        provider_to_clients
            .entry(provider.clone())
            .or_default()
            .push(id.to_owned());
        let root = PathBuf::from(
            client
                .data()
                .resolve_path_with_env_strategy(&home, env.use_env_roots),
        );
        match root.try_exists() {
            Ok(true) if root.is_dir() => roots.push(RootHit {
                path: root.to_string_lossy().into_owned(),
                provider,
                files: 0,
            }),
            Err(_) => {
                failed.insert(provider);
            }
            _ => {}
        }
        // A custom directory can be a Codex tree or an entire alternate home.
        for dir in extra.iter().filter(|dir| dir.is_dir()) {
            let path = PathBuf::from(
                client
                    .data()
                    .resolve_path_with_env_strategy(&dir.to_string_lossy(), false),
            );
            if path.exists() && path != *dir {
                settings
                    .extra_scan_paths
                    .entry(id.into())
                    .or_default()
                    .push(path);
            }
        }
    }
    for root in &native.roots {
        let id = match root.provider.id() {
            "codex" => "codex",
            "claude_code" if env.claude_config_dir.is_some()
                || extra.iter().any(|d| Path::new(&root.path).starts_with(d)) =>
            {
                "claude"
            }
            _ => continue,
        };
        let p = PathBuf::from(&root.path);
        let entry = settings.extra_scan_paths.entry(id.into()).or_default();
        if !entry.contains(&p) {
            entry.push(p);
        }
    }
    let scan =
        tok::scan_all_clients_with_scanner_settings(&home, &clients, env.use_env_roots, &settings);
    let mut sources = inventory(&scan);
    if scan.devin_session_unreadable > 0 {
        failed.insert(Provider::new("devin-cli"));
    }

    // Track every Codex/Claude Code file discovered by tokscale-core so state.rs
    // preserves tokscale-core's cross-file forked-child and archived deduplication.
    let mut tokscale_covered = BTreeSet::new();
    for provider in [Provider::Codex, Provider::ClaudeCode] {
        if let Some(paths) = sources.get(&provider) {
            for p in paths {
                tokscale_covered.insert((provider.clone(), collect::transcript_base_key(p)));
            }
        }
    }

    // Native collect.rs incrementally caches Antigravity and DSH per-file by (mtime, size).
    // Keep Codex and Claude Code routed through tokscale-core (with per-provider stamp cache)
    // so cross-file forked-child replay and out-of-order token_count dedup always run.
    let mut tokscale_only = sources.clone();
    for provider in [Provider::Antigravity, Provider::Dsh] {
        let bases: BTreeSet<_> = native
            .files
            .iter()
            .filter(|(_, p)| **p == provider)
            .map(|(path, _)| collect::transcript_base_key(path))
            .collect();
        if let Some(paths) = tokscale_only.get_mut(&provider) {
            paths.retain(|p| !bases.contains(&collect::transcript_base_key(p)));
            if paths.is_empty() {
                tokscale_only.remove(&provider);
            }
        }
    }

    let cache_valid = !full && prev_cache.version == ENGINE_CACHE_VERSION;
    let mut sessions = Sessions::new();
    let mut next_cache = EngineCache {
        version: ENGINE_CACHE_VERSION,
        providers: BTreeMap::new(),
    };
    let mut current_stamps: BTreeMap<Provider, BTreeMap<PathBuf, (u128, u64)>> = BTreeMap::new();
    let mut changed_providers = BTreeSet::new();
    let mut changed_local_clients = Vec::new();
    let mut parse_cursor = false;

    for (provider, paths) in &tokscale_only {
        if paths.is_empty() {
            continue;
        }
        let (stamps, had_err) = stamp_paths(paths);
        if cache_valid && !had_err {
            if let Some(cached) = prev_cache.providers.get(provider) {
                if cached.stamps == stamps {
                    for (session_id, rows) in &cached.sessions {
                        let entry = sessions
                            .entry((provider.clone(), session_id.clone()))
                            .or_default();
                        for row in rows {
                            entry.entry(row.key.clone()).or_default().add(&row.counts)?;
                        }
                    }
                    next_cache.providers.insert(provider.clone(), cached.clone());
                    continue;
                }
            }
        }
        current_stamps.insert(provider.clone(), stamps);
        changed_providers.insert(provider.clone());
        if provider.id() == "cursor" {
            parse_cursor = true;
        } else if let Some(ids) = provider_to_clients.get(provider) {
            for id in ids {
                if !changed_local_clients.contains(id) {
                    changed_local_clients.push(id.clone());
                }
            }
        } else {
            let id = provider.id().to_owned();
            if !changed_local_clients.contains(&id) {
                changed_local_clients.push(id);
            }
        }
    }

    let parsed_providers = changed_providers.len();
    if !changed_local_clients.is_empty() {
        let parsed = tok::parse_local_clients(LocalParseOptions {
            home_dir: Some(home),
            use_env_roots: env.use_env_roots,
            clients: Some(changed_local_clients),
            scanner_settings: settings,
            ..Default::default()
        })
        .map_err(anyhow::Error::msg)?;
        for m in parsed.messages {
            let provider = Provider::new(&m.client);
            if !changed_providers.contains(&provider) {
                continue;
            }
            record(
                &mut sessions,
                &m.client,
                &m.session_id,
                &m.model_id,
                m.timestamp,
                [m.input, m.cache_read, m.cache_write, m.reasoning, m.output],
                m.message_count,
            )?;
        }
    }

    // Cursor is the only non-parse_local client. Only read its local exports when changed.
    if parse_cursor {
        let mut seen = BTreeSet::new();
        for path in scan.get(ClientId::Cursor) {
            for m in tok::sessions::cursor::parse_cursor_file_deduped(path) {
                if m.dedup_key.is_some_and(|key| !seen.insert(key)) {
                    continue;
                }
                let t = m.tokens;
                record(
                    &mut sessions,
                    "cursor",
                    &m.session_id,
                    &m.model_id,
                    m.timestamp,
                    [t.input, t.cache_read, t.cache_write, t.reasoning, t.output],
                    m.message_count,
                )?;
            }
        }
    }

    for provider in &changed_providers {
        if let Some(stamps) = current_stamps.remove(provider) {
            let mut by_session: BTreeMap<String, Vec<Bucket>> = BTreeMap::new();
            for ((p, session_id), totals) in &sessions {
                if p == provider {
                    by_session.insert(session_id.clone(), buckets(totals.clone()));
                }
            }
            next_cache.providers.insert(
                provider.clone(),
                CachedProvider {
                    stamps,
                    sessions: by_session,
                },
            );
        }
    }

    for provider in [Provider::Codex, Provider::ClaudeCode] {
        let bases: BTreeSet<_> = native
            .files
            .iter()
            .filter(|(_, p)| **p == provider)
            .map(|(path, _)| collect::transcript_base_key(path))
            .collect();
        if let Some(paths) = sources.get_mut(&provider) {
            paths.retain(|p| !bases.contains(&collect::transcript_base_key(p)));
        }
    }
    for (path, provider) in &native.files {
        sources
            .entry(provider.clone())
            .or_default()
            .insert(path.clone());
    }
    let mut hits = BTreeMap::new();
    for root in roots {
        hits.insert((root.provider, PathBuf::from(root.path)), 0);
    }
    for (provider, paths) in &sources {
        let candidates: Vec<_> = hits
            .keys()
            .filter(|(p, _)| p == provider)
            .map(|(_, r)| r.clone())
            .collect();
        for path in paths {
            let root = candidates
                .iter()
                .filter(|r| path.starts_with(r))
                .max_by_key(|r| r.as_os_str().len())
                .map(PathBuf::as_path)
                .unwrap_or_else(|| path.parent().unwrap_or(path));
            *hits.entry((provider.clone(), root.to_owned())).or_default() += 1;
        }
    }
    let roots = hits
        .into_iter()
        .map(|((provider, path), files)| RootHit {
            provider,
            path: path.to_string_lossy().into_owned(),
            files,
        })
        .collect();
    Ok(Engine {
        sources,
        sessions,
        roots,
        failed,
        cache: next_cache,
        tokscale_covered,
        parsed_providers,
    })
}
