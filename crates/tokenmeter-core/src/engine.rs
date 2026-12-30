//! Tokscale returns session messages, not filenames. Keep source inventory separate
//! from session ownership so overlapping roots cannot multiply usage.
use super::*;
use chrono::DateTime;
use std::path::{Path, PathBuf};
use tokscale_core::{self as tok, ClientId, LocalParseOptions, ScannerSettings};

pub(crate) type Sources = BTreeMap<Provider, BTreeSet<PathBuf>>;
pub(crate) type Sessions = BTreeMap<(Provider, String), Totals>;

pub(crate) struct Engine {
    pub sources: Sources,
    pub sessions: Sessions,
    pub roots: Vec<RootHit>,
    pub failed: BTreeSet<Provider>,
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
) -> Result<Engine> {
    let home = home.to_string_lossy().into_owned();
    let mut settings = ScannerSettings::default();
    let mut clients = vec!["synthetic".to_owned()];
    let mut roots = native.roots.clone();
    let mut failed = BTreeSet::new();
    for client in ClientId::iter() {
        let id = client.as_str();
        clients.push(id.to_owned());
        let provider = Provider::new(id);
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
            "codex" if extra.iter().any(|d| Path::new(&root.path).starts_with(d)) => "codex",
            "claude_code" if env.claude_config_dir.is_some() => "claude",
            _ => continue,
        };
        settings
            .extra_scan_paths
            .entry(id.into())
            .or_default()
            .push(PathBuf::from(&root.path));
    }
    let scan =
        tok::scan_all_clients_with_scanner_settings(&home, &clients, env.use_env_roots, &settings);
    let mut sources = inventory(&scan);
    if scan.devin_session_unreadable > 0 {
        failed.insert(Provider::new("devin-cli"));
    }
    let parsed = tok::parse_local_clients(LocalParseOptions {
        home_dir: Some(home),
        use_env_roots: env.use_env_roots,
        clients: Some(clients),
        scanner_settings: settings,
        ..Default::default()
    })
    .map_err(anyhow::Error::msg)?;
    let mut sessions = Sessions::new();
    for m in parsed.messages {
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
    // Cursor is the only non-parse_local client. Only read its local exports.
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
    })
}
