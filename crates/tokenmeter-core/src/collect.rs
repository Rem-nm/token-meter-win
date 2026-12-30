use super::*;
use chrono::{DateTime, Datelike, NaiveDateTime, Utc};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

fn basename(path: &Path) -> &str {
    path.file_name()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
}
fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}
fn is_electron_cache(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cache"
            | "code cache"
            | "gpucache"
            | "dawncache"
            | "dawngraphitecache"
            | "dawnwebgpucache"
            | "crashpad"
            | "blob_storage"
            | "service worker"
            | "session storage"
            | "local storage"
            | "indexeddb"
            | "network"
            | "webstorage"
            | "shared dictionary"
    )
}

#[derive(Clone, Debug, Default)]
pub struct EnvDirs {
    pub use_env_roots: bool,
    pub codex_home: Option<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub claude_config_dir: Option<PathBuf>,
}

impl EnvDirs {
    pub fn from_env() -> Self {
        let var = |k| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Self {
            use_env_roots: true,
            codex_home: var("CODEX_HOME"),
            local_appdata: var("LOCALAPPDATA"),
            claude_config_dir: var("CLAUDE_CONFIG_DIR"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RootHit {
    pub path: String,
    pub provider: Provider,
    pub files: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Discovery {
    pub files: BTreeMap<PathBuf, Provider>,
    pub roots: Vec<RootHit>,
    pub failed_prefixes: Vec<PathBuf>,
}

fn join_parts(base: &Path, parts: &[&str]) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in parts {
        p.push(part);
    }
    p
}

fn is_zstd_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zst") || e.eq_ignore_ascii_case("zstd"))
}

fn is_jsonl_or_zstd(name: &str) -> bool {
    name.ends_with(".jsonl") || name.ends_with(".jsonl.zst") || name.ends_with(".jsonl.zstd")
}

pub(crate) fn transcript_base_key(path: &Path) -> PathBuf {
    if is_zstd_path(path) {
        path.with_extension("")
    } else {
        path.to_path_buf()
    }
}

fn transcript_rank(path: &Path) -> u8 {
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("jsonl") => 0,
        Some(e) if e.eq_ignore_ascii_case("zst") => 1,
        Some(e) if e.eq_ignore_ascii_case("zstd") => 2,
        _ => 3,
    }
}

fn dedup_compressed_siblings(files: &mut BTreeMap<PathBuf, Provider>) {
    let mut best: BTreeMap<(Provider, PathBuf), (u8, PathBuf)> = BTreeMap::new();
    let mut drop = vec![];
    for (path, provider) in files.iter() {
        if !matches!(provider.id(), "codex" | "claude_code") {
            continue;
        }
        let key = (provider.clone(), transcript_base_key(path));
        let rank = transcript_rank(path);
        match best.get_mut(&key) {
            Some((best_rank, best_path)) => {
                if rank < *best_rank {
                    drop.push(std::mem::replace(best_path, path.clone()));
                    *best_rank = rank;
                } else {
                    drop.push(path.clone());
                }
            }
            None => {
                best.insert(key, (rank, path.clone()));
            }
        }
    }
    for p in drop {
        files.remove(&p);
    }
}

fn candidate_roots(
    home: &Path,
    appdata: &Path,
    env: &EnvDirs,
    extra_codex: &[PathBuf],
) -> (Vec<(PathBuf, Provider, bool)>, Vec<PathBuf>) {
    let [ag, codex, claude, dsh] = [
        Provider::Antigravity,
        Provider::Codex,
        Provider::ClaudeCode,
        Provider::Dsh,
    ];
    let mut failed_prefixes = vec![];
    let mut roots: Vec<(PathBuf, Provider, bool)> = vec![
        (
            join_parts(home, &[".gemini", "antigravity-cli", "brain"]),
            ag.clone(),
            false,
        ),
        (
            join_parts(home, &[".gemini", "antigravity", "brain"]),
            ag.clone(),
            false,
        ),
        (appdata.join("Antigravity"), ag.clone(), true),
        (
            join_parts(home, &[".codex", "sessions"]),
            codex.clone(),
            false,
        ),
        (
            join_parts(home, &[".codex", "archived_sessions"]),
            codex.clone(),
            false,
        ),
        (
            join_parts(appdata, &["Codex", "sessions"]),
            codex.clone(),
            false,
        ),
        (
            join_parts(appdata, &["Codex", "archived_sessions"]),
            codex.clone(),
            false,
        ),
        (
            join_parts(home, &[".claude", "projects"]),
            claude.clone(),
            false,
        ),
        (join_parts(home, &[".dsh", "sessions"]), dsh.clone(), false),
    ];
    if let Some(base) = &env.codex_home {
        roots.push((base.join("sessions"), codex.clone(), false));
        roots.push((base.join("archived_sessions"), codex.clone(), false));
    }
    let mut local_bases = vec![join_parts(home, &["AppData", "Local"])];
    if let Some(p) = &env.local_appdata {
        if !local_bases.contains(p) {
            local_bases.push(p.clone());
        }
    }
    for local in local_bases {
        let base = local.join("Codex");
        roots.push((base.join("sessions"), codex.clone(), false));
        roots.push((base.join("archived_sessions"), codex.clone(), false));
        let packages = local.join("Packages");
        match fs::read_dir(&packages) {
            Ok(entries) => {
                for entry in entries {
                    let Ok(entry) = entry else {
                        failed_prefixes.push(packages.clone());
                        continue;
                    };
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with("openai.codex")
                        && entry.file_type().is_ok_and(|t| t.is_dir())
                    {
                        let pkg = entry.path();
                        for sub in [
                            &["LocalCache", "Local", ".codex"][..],
                            &["LocalCache", "Roaming", ".codex"][..],
                            &["LocalCache", "UserProfile", ".codex"][..],
                            &["LocalCache", ".codex"][..],
                            &["LocalState", ".codex"][..],
                            &["LocalState"][..],
                            &["LocalCache", "Local", "Codex"][..],
                            &["LocalCache", "Roaming", "Codex"][..],
                        ] {
                            let c = join_parts(&pkg, sub);
                            roots.push((c.join("sessions"), codex.clone(), false));
                            roots.push((c.join("archived_sessions"), codex.clone(), false));
                        }
                    }
                }
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                failed_prefixes.push(packages);
            }
            Err(_) => {}
        }
    }
    if let Some(claude_home) = &env.claude_config_dir {
        roots.push((claude_home.join("projects"), claude.clone(), false));
    }
    for dir in extra_codex {
        match fs::metadata(dir) {
            Ok(meta) if meta.is_dir() => {
                let mut found_child = false;
                for (name, provider) in [
                    ("sessions", &codex),
                    ("archived_sessions", &codex),
                    (".codex/sessions", &codex),
                    (".codex/archived_sessions", &codex),
                    (".dsh/sessions", &dsh),
                    (".claude/projects", &claude),
                    (".gemini/antigravity-cli/brain", &ag),
                    (".gemini/antigravity/brain", &ag),
                ] {
                    let child = dir.join(name);
                    match fs::metadata(&child) {
                        Ok(m) if m.is_dir() => {
                            roots.push((child, provider.clone(), false));
                            found_child = true;
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(_) => {
                            failed_prefixes.push(child);
                        }
                    }
                }
                if !found_child {
                    roots.push((dir.clone(), codex.clone(), false));
                }
            }
            Ok(_) => {
                failed_prefixes.push(dir.clone());
            }
            Err(_) => {
                // Whether NotFound (disconnected drive/WSL mount) or PermissionDenied,
                // keep prior snapshots under an explicitly configured root until it returns.
                failed_prefixes.push(dir.clone());
            }
        }
    }
    (roots, failed_prefixes)
}

pub fn watch_roots(
    home: &Path,
    appdata: &Path,
    env: &EnvDirs,
    extra_codex: &[PathBuf],
) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    let (roots, _) = candidate_roots(home, appdata, env, extra_codex);
    for (root, _, skip_cache) in roots {
        if skip_cache || !root.is_dir() {
            continue;
        }
        let key = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if seen.insert(key) {
            out.push(root);
        }
    }
    out
}

pub fn discover(home: &Path, appdata: &Path) -> Result<BTreeMap<PathBuf, Provider>> {
    discover_with_extra(home, appdata, &EnvDirs::from_env(), &[])
}

pub fn discover_with_extra(
    home: &Path,
    appdata: &Path,
    env: &EnvDirs,
    extra_codex: &[PathBuf],
) -> Result<BTreeMap<PathBuf, Provider>> {
    Ok(discover_with_diagnostics(home, appdata, env, extra_codex)?.files)
}

pub fn discover_with_diagnostics(
    home: &Path,
    appdata: &Path,
    env: &EnvDirs,
    extra_codex: &[PathBuf],
) -> Result<Discovery> {
    let mut files = BTreeMap::new();
    let mut root_files: Vec<(PathBuf, Provider, Vec<PathBuf>)> = vec![];
    let mut seen_roots = BTreeSet::new();
    let (roots, mut failed_prefixes) = candidate_roots(home, appdata, env, extra_codex);
    for (root, provider, skip_cache) in roots {
        match root.try_exists() {
            Ok(false) => continue,
            Err(_) => {
                failed_prefixes.push(root);
                continue;
            }
            Ok(true) => {}
        }
        let key = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if !seen_roots.insert((key, provider.clone())) {
            continue;
        }
        let mut matched = vec![];
        let walker = WalkDir::new(&root)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(move |e| {
                !(skip_cache && e.file_type().is_dir() && is_electron_cache(basename(e.path())))
            });
        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    failed_prefixes.push(err.path().unwrap_or(&root).to_path_buf());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let name = basename(path).to_ascii_lowercase();
            if match provider.id() {
                "antigravity" => {
                    name == "transcript.jsonl"
                        && basename(parent(path)).eq_ignore_ascii_case("logs")
                        && basename(parent(parent(path))).eq_ignore_ascii_case(".system_generated")
                }
                "dsh" => [".jsonl", ".zst", ".zstd"]
                    .iter()
                    .any(|ext| name.ends_with(ext)),
                _ => is_jsonl_or_zstd(&name),
            } {
                let owned = path.to_owned();
                files
                    .entry(owned.clone())
                    .or_insert_with(|| provider.clone());
                matched.push(owned);
            }
        }
        root_files.push((root, provider, matched));
    }
    dedup_compressed_siblings(&mut files);
    let hits = root_files
        .into_iter()
        .map(|(root, provider, matched)| RootHit {
            path: root.to_string_lossy().into_owned(),
            provider,
            files: matched
                .into_iter()
                .filter(|p| files.contains_key(p))
                .count(),
        })
        .collect();
    Ok(Discovery {
        files,
        roots: hits,
        failed_prefixes,
    })
}

fn name<'a>(v: &'a Value, default: &'a str) -> &'a str {
    v.as_str()
        .map(str::trim)
        .filter(|s| valid_name(s))
        .unwrap_or(default)
}
fn mid(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty() && printable(s))
}
fn count(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| {
            v.as_str()
                .filter(|s| s.len() <= 19 && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse().ok())
        })
        .filter(|x| *x <= i64::MAX as u64)
        .unwrap_or_default()
}
fn utc(v: &Value) -> Option<DateTime<Utc>> {
    let s = v.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.to_utc())
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(&s.replace(' ', "T"), "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|d| d.and_utc())
        })
}
fn codex_counts(v: &Value) -> [u64; 6] {
    [
        "input_tokens",
        "cached_input_tokens",
        "cache_write_input_tokens",
        "reasoning_output_tokens",
        "output_tokens",
        "total_tokens",
    ]
    .map(|k| count(&v[k]))
}
fn nonempty(v: &Value) -> bool {
    v.as_object().is_some_and(|obj| !obj.is_empty())
}

pub(crate) fn event(
    provider: Provider,
    ts: DateTime<Utc>,
    session: &str,
    model: &str,
    [uncached_input, cache_read, cache_write, reasoning_output, other_output]: [u64; 5],
) -> Bucket {
    let session_ids = Some(session.trim())
        .filter(|s| valid_name(s))
        .map(String::from)
        .into_iter()
        .collect();
    Bucket {
        key: Key {
            provider,
            bucket_hour: ts.format("%Y-%m-%dT%H:00:00Z").to_string(),
            model: model.into(),
        },
        counts: Counts {
            uncached_input,
            cache_read,
            cache_write,
            reasoning_output,
            other_output,
            requests: 1,
            session_ids,
        },
    }
}

pub fn parse(path: &Path, provider: Provider) -> Result<Vec<Bucket>> {
    parse_compatible(path, provider).map(|(rows, _)| rows)
}

pub(crate) fn parse_compatible(path: &Path, provider: Provider) -> Result<(Vec<Bucket>, bool)> {
    let mut compatibility = provider == Provider::Antigravity;
    let file = File::open(path)?;
    let source: Box<dyn Read> =
        if matches!(provider.id(), "dsh" | "codex" | "claude_code") && is_zstd_path(path) {
            Box::new(zstd::Decoder::new(file)?)
        } else {
            Box::new(file)
        };
    let raw_stem = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let stem = if is_zstd_path(path) && raw_stem.to_ascii_lowercase().ends_with(".jsonl") {
        &raw_stem[..raw_stem.len() - 6]
    } else {
        raw_stem
    };
    let mut session = if provider == Provider::Dsh {
        basename(parent(path))
    } else {
        stem
    }
    .to_owned();
    let mut model = String::from("codex-unknown");
    let mut model_from_turn = false;
    let mut prev: Option<[u64; 6]> = None;
    let mut codex_events = 0usize;
    let mut codex_records: Vec<Bucket> = vec![];
    let mut seen_resp = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let (mut ids, mut requests, mut messages) = (
        BTreeMap::new(),
        BTreeMap::new(),
        BTreeMap::<usize, Bucket>::new(),
    );
    let mut totals = Totals::new();
    let mut add = |b: Bucket| -> Result<()> {
        if b.key.bucket_hour.as_str() >= "2020" && b.key.bucket_hour.len() == 20 {
            totals.entry(b.key).or_default().add(&b.counts)?;
        }
        Ok(())
    };
    for (i, line) in BufReader::new(source).split(b'\n').enumerate() {
        let raw = line?;
        let slice = if i == 0 {
            raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&raw)
        } else {
            &raw
        };
        let Ok(r) = serde_json::from_slice::<Value>(slice) else {
            continue;
        };
        let p = &r["payload"];
        match (provider.id(), r["type"].as_str().unwrap_or("")) {
            ("antigravity", "PLANNER_RESPONSE") => {
                let Some(ts) = utc(&r["created_at"]) else {
                    continue;
                };
                let logs = parent(path);
                let dir = if basename(parent(logs)).eq_ignore_ascii_case(".system_generated") {
                    parent(parent(logs))
                } else {
                    logs
                };
                add(event(
                    provider.clone(),
                    ts,
                    basename(dir),
                    name(&r["model"], "unknown"),
                    [
                        count(&r["input_tokens"]),
                        count(
                            r.get("cached_input_tokens")
                                .unwrap_or(&r["cache_read_tokens"]),
                        ),
                        count(&r["cache_creation_input_tokens"]),
                        count(&r["thoughts_token_count"]),
                        count(&r["output_tokens"]),
                    ],
                ))?;
            }
            ("codex", "session_meta") => {
                if p["originator"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("openclaw"))
                {
                    // Tokscale attributes this mirror to its OpenClaw session.
                    return Ok((vec![], false));
                }
                let sid = if p["id"].is_string() {
                    &p["id"]
                } else {
                    &p["session_id"]
                };
                session = name(sid, &session).into();
            }
            ("codex", "world_state") if !model_from_turn => {
                let ws_model = name(&p["state"]["model"], "");
                if !ws_model.is_empty() {
                    model = ws_model.into();
                }
            }
            ("codex", "turn_context") => {
                let turn_model = name(&p["model"], "");
                if !turn_model.is_empty() {
                    model = turn_model.into();
                    model_from_turn = true;
                }
            }
            ("codex", "token_usage_record") => {
                let u = &p["usage"];
                let Some(ts) = utc(&r["timestamp"]) else {
                    continue;
                };
                if !nonempty(u) {
                    continue;
                }
                if let Some(rid) = mid(&p["response_id"]) {
                    if !seen_resp.insert(rid.to_owned()) {
                        continue;
                    }
                }
                let [input, read, write, reason, out, _] = codex_counts(u);
                if [input, read, write, reason, out].iter().any(|&v| v > 0) {
                    codex_records.push(event(
                        provider.clone(),
                        ts,
                        name(&p["session_id"], &session),
                        name(&p["model"], &model),
                        [
                            input.saturating_sub(read),
                            read,
                            write,
                            reason,
                            out.saturating_sub(reason),
                        ],
                    ));
                }
            }
            ("codex", "event_msg") if p["type"] == "token_count" => {
                let info = &p["info"];
                let ev_model = [
                    &info["model"],
                    &info["model_name"],
                    &info["model_info"]["slug"],
                    &p["model"],
                ]
                .into_iter()
                .map(|v| name(v, ""))
                .find(|s| !s.is_empty())
                .unwrap_or(&model);
                let (total, last) = (&info["total_token_usage"], &info["last_token_usage"]);
                // Even an undated sample advances the cumulative baseline.
                let delta = if nonempty(total) {
                    let curr = codex_counts(total);
                    let last_c = codex_counts(last);
                    match prev {
                        None => {
                            prev = Some(curr);
                            curr
                        }
                        Some(old) if old == curr => continue,
                        Some(old) if curr[5] < old[5] => {
                            // Treat minor out-of-order cumulative regressions as stale
                            // snapshots rather than hard resets so we never double-count.
                            let stale = old[5] > 0
                                && curr[5] > 0
                                && (curr[5].saturating_mul(100) >= old[5].saturating_mul(98)
                                    || (last_c[5] > 0
                                        && curr[5].saturating_add(last_c[5]) >= old[5]));
                            if stale {
                                continue;
                            }
                            prev = Some(curr);
                            last_c
                        }
                        Some(old) => {
                            prev = Some(curr);
                            std::array::from_fn(|j| curr[j].saturating_sub(old[j]))
                        }
                    }
                } else if nonempty(last) {
                    let inc = codex_counts(last);
                    let old = prev.unwrap_or_default();
                    prev = Some(std::array::from_fn(|j| old[j].saturating_add(inc[j])));
                    inc
                } else {
                    continue;
                };
                let Some(ts) = utc(&r["timestamp"]) else {
                    continue;
                };
                if delta[..5].iter().any(|&v| v > 0) {
                    let [input, read, write, reason, out, _] = delta;
                    codex_events += 1;
                    add(event(
                        provider.clone(),
                        ts,
                        &session,
                        ev_model,
                        [
                            input.saturating_sub(read),
                            read,
                            write,
                            reason,
                            out.saturating_sub(reason),
                        ],
                    ))?;
                }
            }
            ("claude_code", "assistant") => {
                let m = &r["message"];
                let u = &m["usage"];
                let Some(ts) = utc(&r["timestamp"]) else {
                    continue;
                };
                if !u.is_object() {
                    continue;
                }
                let (id, req) = (mid(&m["id"]), mid(&r["requestId"]));
                compatibility |= id.is_none() && req.is_some();
                let key = id
                    .and_then(|s| ids.get(s))
                    .or_else(|| req.and_then(|s| requests.get(s)))
                    .copied()
                    .unwrap_or(i);
                if let Some(s) = id {
                    ids.insert(s.to_owned(), key);
                }
                if let Some(s) = req {
                    requests.insert(s.to_owned(), key);
                }
                let b = event(
                    provider.clone(),
                    ts,
                    name(&r["sessionId"], stem),
                    name(&m["model"], "claude-unknown"),
                    [
                        count(&u["input_tokens"]),
                        count(&u["cache_read_input_tokens"]),
                        count(&u["cache_creation_input_tokens"]),
                        0,
                        count(&u["output_tokens"]),
                    ],
                );
                if messages
                    .get(&key)
                    .is_none_or(|old| b.counts.tokens() >= old.counts.tokens())
                {
                    messages.insert(key, b);
                }
            }
            ("dsh", "session") => {
                session = name(&r["id"], &session).to_owned();
            }
            ("dsh", "assistant/message") => {
                let data = &r["data"];
                let u = &data["usage"];
                let m = &data["message"];
                let id = &m["id"];
                if !u.is_object()
                    || !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|v| !v.is_empty()))
                {
                    continue;
                }
                let Some(ts) = r["time"]
                    .as_f64()
                    .and_then(|n| DateTime::from_timestamp_micros((n * 1000.).round() as i64))
                    .filter(|t| (1..=9999).contains(&t.year()))
                else {
                    continue;
                };
                if !seen.insert(id.to_string()) {
                    compatibility = true;
                    continue;
                }
                add(event(
                    provider.clone(),
                    ts,
                    &session,
                    name(&m["source"]["model"], "deepseek-unknown"),
                    [
                        count(&u["inputTokens"]),
                        count(&u["cacheReadTokens"]),
                        count(&u["cacheWriteTokens"]),
                        0,
                        count(&u["outputTokens"]),
                    ],
                ))?;
            }
            _ => {}
        }
    }
    if codex_events == 0 {
        for b in codex_records {
            add(b)?;
        }
    }
    for b in messages.into_values() {
        add(b)?;
    }
    compatibility |= provider == Provider::Codex
        && (totals.values().any(|c| c.cache_write > 0) || codex_events == 0);
    Ok((buckets(totals), compatibility))
}
