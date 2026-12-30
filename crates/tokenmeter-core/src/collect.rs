use super::*;
use chrono::{DateTime, Datelike, NaiveDateTime, Utc};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Antigravity,
    ClaudeCode,
    Codex,
    Dsh,
}
impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::Dsh => "dsh",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Dsh => "DSH (DeepSeek)",
        }
    }
}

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
    pub codex_home: Option<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub claude_config_dir: Option<PathBuf>,
}

impl EnvDirs {
    pub fn from_env() -> Self {
        let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        Self {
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

fn candidate_roots(
    home: &Path,
    appdata: &Path,
    env: &EnvDirs,
    extra_codex: &[PathBuf],
) -> (Vec<(PathBuf, Provider, bool)>, Vec<PathBuf>) {
    use Provider::*;
    let mut failed_prefixes = vec![];
    let mut roots: Vec<(PathBuf, Provider, bool)> = vec![
        (home.join(".gemini/antigravity-cli/brain"), Antigravity, false),
        (home.join(".gemini/antigravity/brain"), Antigravity, false),
        (appdata.join("Antigravity"), Antigravity, true),
        (home.join(".codex/sessions"), Codex, false),
        (home.join(".codex/archived_sessions"), Codex, false),
        (appdata.join("Codex/sessions"), Codex, false),
        (appdata.join("Codex/archived_sessions"), Codex, false),
        (home.join(".claude/projects"), ClaudeCode, false),
        (home.join(".dsh/sessions"), Dsh, false),
    ];
    if let Some(base) = &env.codex_home {
        roots.push((base.join("sessions"), Codex, false));
        roots.push((base.join("archived_sessions"), Codex, false));
    }
    let mut local_bases = vec![home.join("AppData/Local")];
    if let Some(p) = &env.local_appdata {
        if !local_bases.contains(p) {
            local_bases.push(p.clone());
        }
    }
    for local in local_bases {
        let base = local.join("Codex");
        roots.push((base.join("sessions"), Codex, false));
        roots.push((base.join("archived_sessions"), Codex, false));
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
                            "LocalCache/Local/.codex",
                            "LocalCache/Roaming/.codex",
                            "LocalCache/UserProfile/.codex",
                            "LocalCache/.codex",
                            "LocalState/.codex",
                            "LocalState",
                            "LocalCache/Local/Codex",
                            "LocalCache/Roaming/Codex",
                        ] {
                            let c = pkg.join(sub);
                            roots.push((c.join("sessions"), Codex, false));
                            roots.push((c.join("archived_sessions"), Codex, false));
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
        roots.push((claude_home.join("projects"), ClaudeCode, false));
    }
    for dir in extra_codex {
        match fs::metadata(dir) {
            Ok(meta) if meta.is_dir() => {
                let mut found_child = false;
                for name in ["sessions", "archived_sessions"] {
                    let child = dir.join(name);
                    match fs::metadata(&child) {
                        Ok(m) if m.is_dir() => {
                            roots.push((child, Codex, false));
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
                    roots.push((dir.clone(), Codex, false));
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
    use Provider::*;
    let mut files = BTreeMap::new();
    let mut hits = vec![];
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
        if !seen_roots.insert((key, provider)) {
            continue;
        }
        let mut count = 0usize;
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
            if match provider {
                Antigravity => {
                    name == "transcript.jsonl"
                        && basename(parent(path)).eq_ignore_ascii_case("logs")
                        && basename(parent(parent(path))).eq_ignore_ascii_case(".system_generated")
                }
                Dsh => [".jsonl", ".zst", ".zstd"]
                    .iter()
                    .any(|ext| name.ends_with(ext)),
                _ => name.ends_with(".jsonl"),
            } {
                files.insert(path.to_owned(), provider);
                count += 1;
            }
        }
        hits.push(RootHit {
            path: root.to_string_lossy().into_owned(),
            provider,
            files: count,
        });
    }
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

fn event(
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
    let file = File::open(path)?;
    let source: Box<dyn Read> = if provider == Provider::Dsh
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zst") || e.eq_ignore_ascii_case("zstd"))
    {
        Box::new(zstd::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    let stem = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let mut session = stem.to_owned();
    let mut model = String::from("codex-unknown");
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
        match (provider, r["type"].as_str().unwrap_or("")) {
            (Provider::Antigravity, "PLANNER_RESPONSE") => {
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
                    provider,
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
            (Provider::Codex, "session_meta") => {
                let sid = if p["id"].is_string() {
                    &p["id"]
                } else {
                    &p["session_id"]
                };
                session = name(sid, &session).into();
            }
            (Provider::Codex, "turn_context") => model = name(&p["model"], "codex-unknown").into(),
            (Provider::Codex, "token_usage_record") => {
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
                        provider,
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
            (Provider::Codex, "event_msg") if p["type"] == "token_count" => {
                let info = &p["info"];
                let (total, last) = (&info["total_token_usage"], &info["last_token_usage"]);
                // Even an undated sample advances the cumulative baseline.
                let delta = if nonempty(total) {
                    let curr = codex_counts(total);
                    match prev.replace(curr) {
                        None => curr,
                        Some(old) if old == curr => continue,
                        Some(old) if curr[5] < old[5] => codex_counts(last),
                        Some(old) => std::array::from_fn(|j| curr[j].saturating_sub(old[j])),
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
                        provider,
                        ts,
                        &session,
                        &model,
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
            (Provider::ClaudeCode, "assistant") => {
                let m = &r["message"];
                let u = &m["usage"];
                let Some(ts) = utc(&r["timestamp"]) else {
                    continue;
                };
                if !u.is_object() {
                    continue;
                }
                let (id, req) = (mid(&m["id"]), mid(&r["requestId"]));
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
                    provider,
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
            (Provider::Dsh, "assistant/message") => {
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
                    continue;
                }
                add(event(
                    provider,
                    ts,
                    basename(parent(path)),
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
    Ok(buckets(totals))
}
