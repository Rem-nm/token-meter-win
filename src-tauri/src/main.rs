#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod desktop;

use anyhow::{Context, Result};
use chrono::{Local, Utc};
use config::Config;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tokenmeter_core::{
    live_rate, save_json, summary, watch_roots, Bucket, EnvDirs, PlatformHit, RootHit, State,
};

#[derive(Clone, Copy, Debug)]
pub enum ScanMode {
    LocalOnly,
    Sync { full: bool },
}

struct Runtime {
    dir: PathBuf,
    config: Mutex<Config>,
    rows: RwLock<Arc<Vec<Bucket>>>,
    status: Mutex<Status>,
    watched_roots: Mutex<Vec<PathBuf>>,
    tx: mpsc::Sender<ScanMode>,
    moved: mpsc::Sender<()>,
    rewatch: mpsc::Sender<()>,
    hide_gen: AtomicU64,
    quitting: AtomicBool,
}
impl Runtime {
    fn cfg(&self) -> Config {
        self.config.lock().unwrap().clone()
    }
}
#[derive(Default, Serialize)]
struct Status {
    busy: bool,
    logs: Vec<String>,
    last_scan: String,
    last_sync: String,
    rate_source: String,
    rate_updated: String,
    scan_summary: String,
    scan_roots: Vec<RootHit>,
    platforms: Vec<PlatformHit>,
    #[serde(skip)]
    scan_error: String,
    #[serde(skip)]
    sync_error: String,
    error: String,
}
impl Status {
    fn recompute_error(&mut self) {
        self.error = if !self.scan_error.is_empty() {
            self.scan_error.clone()
        } else {
            self.sync_error.clone()
        };
    }
}
fn notify(app: &AppHandle, reload: bool) {
    let _ = app.emit("changed", reload);
}
fn clock() -> String {
    Local::now().format("%m-%d %H:%M:%S").to_string()
}
fn log(app: &AppHandle, message: String) {
    let rt = app.state::<Runtime>();
    let mut status = rt.status.lock().unwrap();
    status.logs.insert(0, format!("{}  {}", clock(), message));
    status.logs.truncate(20);
}
pub fn enqueue(app: &AppHandle, mode: ScanMode) {
    let _ = app.state::<Runtime>().tx.send(mode);
}
fn tooltip(app: &AppHandle, metrics: &Value) {
    let rt = app.state::<Runtime>();
    let cfg = rt.cfg();
    let last = rt.status.lock().unwrap().last_sync.clone();
    let usd = metrics["today_cost_usd"].as_f64().unwrap_or_default();
    let cost = if cfg.currency == "CNY" {
        format!("¥{:.2}", usd * cfg.rate)
    } else {
        format!("${usd:.2}")
    };
    if let Some(tray) = app.tray_by_id("meter") {
        let _ = tray.set_tooltip(Some(format!(
            "TokenMeter · 今日 {} Token · {cost}\n上次同步 {}",
            metrics["today_tokens"],
            if last.is_empty() { "—" } else { &last }
        )));
    }
}

fn fetch_and_apply_rate(app: &AppHandle, manual: bool) -> Result<(f64, String)> {
    let (rate, source) = live_rate()?;
    let rt = app.state::<Runtime>();
    {
        let mut cfg = rt.config.lock().unwrap();
        if !manual && !cfg.auto_rate {
            return Ok((cfg.rate, String::new()));
        }
        cfg.rate = rate;
        save_json(&rt.dir.join("config.json"), &*cfg)?;
    }
    {
        let mut s = rt.status.lock().unwrap();
        s.rate_source = source.clone();
        s.rate_updated = clock();
    }
    log(
        app,
        format!("实时汇率更新 · 1 USD = {rate:.4} CNY ({source})"),
    );
    notify(app, true);
    Ok((rate, source))
}

fn scan_dirs(app: &AppHandle, cfg: &Config) -> Result<(PathBuf, PathBuf, EnvDirs, Vec<PathBuf>)> {
    let home = app.path().home_dir()?;
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData/Roaming"));
    let extra = cfg.extra_dirs.iter().map(PathBuf::from).collect();
    Ok((home, roaming, EnvDirs::from_env(), extra))
}

fn is_noisy_watch_root(
    path: &std::path::Path,
    app_dir: &std::path::Path,
    home: &std::path::Path,
    roaming: &std::path::Path,
) -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let target = norm(path);
    let app = norm(app_dir);
    if target == app || target.starts_with(&(app + "\\")) {
        return true;
    }
    let home_s = norm(home);
    let roaming_s = norm(roaming);
    let local_s = std::env::var_os("LOCALAPPDATA")
        .map(|v| norm(std::path::Path::new(&v)))
        .unwrap_or_else(|| format!("{home_s}\\appdata\\local"));
    let broad = [
        home_s.clone(),
        format!("{home_s}\\appdata"),
        roaming_s.clone(),
        local_s.clone(),
        format!("{local_s}\\packages"),
        format!("{home_s}\\.config"),
        format!("{home_s}\\.local"),
        format!("{home_s}\\.local\\share"),
        format!("{roaming_s}\\antigravity"),
        format!("{roaming_s}\\claude"),
        format!("{roaming_s}\\code"),
        format!("{roaming_s}\\code\\user"),
        format!("{roaming_s}\\code\\user\\globalstorage"),
        format!("{roaming_s}\\code\\user\\workspacestorage"),
        format!("{roaming_s}\\cursor"),
        format!("{roaming_s}\\cursor\\user"),
        format!("{roaming_s}\\cursor\\user\\globalstorage"),
        format!("{roaming_s}\\windsurf"),
        format!("{roaming_s}\\trae"),
        format!("{roaming_s}\\kiro"),
        format!("{roaming_s}\\cherrystudio"),
        format!("{roaming_s}\\devin"),
    ];
    broad.iter().any(|b| target == *b)
}

fn is_relevant_watch_event(event: &notify::Event, app_dir: &std::path::Path) -> bool {
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    ) {
        return false;
    }
    if event.paths.is_empty() {
        return false;
    }
    let app = app_dir
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    event.paths.iter().any(|path| {
        let s = path
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        if s == app || s.starts_with(&(app.clone() + "\\")) {
            return false;
        }
        for comp in path.components() {
            let part = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
            if matches!(
                part.as_str(),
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
                    | "cacheddata"
                    | "cachedextensions"
                    | "ebwebview"
                    | "temp"
                    | "tmp"
            ) {
                return false;
            }
        }
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name.ends_with(".tmp") || name.ends_with(".lock") || name.ends_with(".log") {
            return false;
        }
        if name.ends_with("-wal") || name.ends_with("-shm") {
            return true;
        }
        match path
            .extension()
            .and_then(|v| v.to_str())
            .map(|v| v.to_ascii_lowercase())
            .as_deref()
        {
            Some(
                "jsonl" | "zst" | "zstd" | "json" | "db" | "sqlite" | "sqlite3" | "wal" | "csv"
                | "ldb" | "sst" | "pb" | "vscdb",
            ) => true,
            None => matches!(event.kind, EventKind::Create(_)),
            _ => false,
        }
    })
}

fn desired_roots(
    app: &AppHandle,
    home: &std::path::Path,
    roaming: &std::path::Path,
    env: &EnvDirs,
    extra: &[PathBuf],
) -> Vec<PathBuf> {
    let rt = app.state::<Runtime>();
    let mut roots = watch_roots(home, roaming, env, extra);
    let hits = rt.status.lock().unwrap().scan_roots.clone();
    roots.extend(
        hits.into_iter()
            .filter(|r| r.files > 0)
            .map(|r| PathBuf::from(r.path))
            .filter(|p| p.is_dir() && !is_noisy_watch_root(p, &rt.dir, home, roaming)),
    );
    roots.sort();
    roots.dedup();
    roots
}

fn collect(app: &AppHandle, mode: ScanMode) {
    let rt = app.state::<Runtime>();
    let cfg = rt.cfg();
    let scan_result: Result<(State, PathBuf, Value, usize, String)> = (|| {
        let (home, roaming, env_dirs, extra) = scan_dirs(app, &cfg)?;
        let full = matches!(mode, ScanMode::Sync { full: true });
        let path = rt.dir.join("state.json");
        let mut state = State::load(&path).context("无法读取扫描状态")?;
        if rt.rows.read().unwrap().is_empty() {
            let cached = state.totals()?;
            if !cached.is_empty() {
                *rt.rows.write().unwrap() = Arc::new(cached);
                notify(app, true);
            }
        }
        let report = state
            .scan_resilient(&home, &roaming, &env_dirs, &extra, full)
            .context("日志读取失败，将在下次扫描重试")?;
        let mut scan_summary = format!(
            "{} 个平台 · {} 个文件",
            report.platforms.len(),
            report.discovered.values().sum::<usize>()
        );
        if !report.skipped.is_empty() {
            scan_summary.push_str(&format!(" · 跳过 {} 个写入中/异常项", report.skipped.len()));
        }
        let rows = report.rows;
        let metrics = summary(&rows, "24h", &cfg.env, "all", Utc::now())?["budget_metrics"].clone();
        let count = rows.len();
        *rt.rows.write().unwrap() = Arc::new(rows);
        {
            let mut s = rt.status.lock().unwrap();
            s.last_scan = clock();
            s.scan_summary = scan_summary.clone();
            s.scan_roots = report.roots;
            s.platforms = report.platforms;
            s.scan_error = if report.skipped.is_empty() {
                String::new()
            } else {
                format!("扫描不完整，保留上次数据 · {}", report.skipped[0])
            };
            s.recompute_error();
        }
        let roots = desired_roots(app, &home, &roaming, &env_dirs, &extra);
        if *rt.watched_roots.lock().unwrap() != roots {
            let _ = rt.rewatch.send(());
        }
        tooltip(app, &metrics);
        notify(app, true);
        save_json(&path, &state).context("无法保存扫描状态")?;
        Ok((state, path, metrics, count, scan_summary))
    })();

    let (mut state, path, metrics, count, scan_summary) = match scan_result {
        Ok(v) => v,
        Err(e) => {
            let msg = e.to_string();
            log(app, msg.clone());
            let mut s = rt.status.lock().unwrap();
            s.scan_error = msg;
            s.recompute_error();
            return;
        }
    };

    if matches!(mode, ScanMode::LocalOnly) {
        return;
    }

    if cfg.server.is_empty() {
        log(
            app,
            format!("本机扫描完成 · {count} 个小时分组（{scan_summary}）"),
        );
        return;
    }

    let full = matches!(mode, ScanMode::Sync { full: true });
    let sync_result: Result<usize> = (|| {
        let remote = config::remote(&cfg.server, "")?;
        state.upload(&path, &cfg.server, &cfg.env, full, |body, n| {
            remote.ingest(body, n)
        })
    })();
    match sync_result {
        Ok(n) => {
            {
                let mut s = rt.status.lock().unwrap();
                s.last_sync = clock();
                s.sync_error.clear();
                s.recompute_error();
            }
            tooltip(app, &metrics);
            log(app, format!("同步完成 · 更新 {n} 个分组（{scan_summary}）"));
        }
        Err(e) => {
            let msg = e.to_string();
            log(app, msg.clone());
            let mut s = rt.status.lock().unwrap();
            s.sync_error = msg;
            s.recompute_error();
        }
    }
}

fn watch_loop(app: AppHandle, rewatch: mpsc::Receiver<()>) {
    const QUIET_DEBOUNCE: Duration = Duration::from_secs(4);
    const MAX_COALESCE: Duration = Duration::from_secs(12);
    const MIN_COOLDOWN: Duration = Duration::from_secs(20);
    let app_dir = app.state::<Runtime>().dir.clone();
    let mut last_trigger: Option<Instant> = None;
    loop {
        let cfg = app.state::<Runtime>().cfg();
        let Ok((home, roaming, env_dirs, extra)) = scan_dirs(&app, &cfg) else {
            let _ = rewatch.recv_timeout(Duration::from_secs(60));
            continue;
        };
        let (ev_tx, ev_rx) = mpsc::channel();
        let filter_dir = app_dir.clone();
        let watcher = RecommendedWatcher::new(
            move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res {
                    if is_relevant_watch_event(&event, &filter_dir) {
                        let _ = ev_tx.send(());
                    }
                }
            },
            notify::Config::default(),
        );
        let Ok(mut watcher) = watcher else {
            let _ = rewatch.recv_timeout(Duration::from_secs(300));
            continue;
        };
        let roots = desired_roots(&app, &home, &roaming, &env_dirs, &extra);
        for dir in &roots {
            let _ = watcher.watch(dir, RecursiveMode::Recursive);
        }
        *app.state::<Runtime>().watched_roots.lock().unwrap() = roots;
        loop {
            if rewatch.try_recv().is_ok() {
                while rewatch.try_recv().is_ok() {}
                break;
            }
            match ev_rx.recv_timeout(Duration::from_secs(3)) {
                Ok(()) => {
                    let burst_start = Instant::now();
                    while burst_start.elapsed() < MAX_COALESCE
                        && ev_rx.recv_timeout(QUIET_DEBOUNCE).is_ok()
                    {}
                    if let Some(prev) = last_trigger {
                        let wait = MIN_COOLDOWN.saturating_sub(prev.elapsed());
                        if !wait.is_zero() {
                            if rewatch.recv_timeout(wait).is_ok() {
                                while rewatch.try_recv().is_ok() {}
                                break;
                            }
                            while ev_rx.try_recv().is_ok() {}
                        }
                    }
                    last_trigger = Some(Instant::now());
                    enqueue(&app, ScanMode::LocalOnly);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

fn merge_mode(a: ScanMode, b: ScanMode) -> ScanMode {
    match (a, b) {
        (ScanMode::Sync { full: f1 }, ScanMode::Sync { full: f2 }) => {
            ScanMode::Sync { full: f1 || f2 }
        }
        (ScanMode::Sync { full }, _) | (_, ScanMode::Sync { full }) => ScanMode::Sync { full },
        _ => ScanMode::LocalOnly,
    }
}

fn sync_interval(rt: &Runtime) -> Duration {
    Duration::from_secs(rt.cfg().minutes.clamp(1, 1440) * 60)
}

fn worker(app: AppHandle, rx: mpsc::Receiver<ScanMode>) {
    let rt = app.state::<Runtime>();
    let mut mode = ScanMode::Sync { full: false };
    let mut next_sync = Instant::now();
    loop {
        if Instant::now() >= next_sync {
            mode = merge_mode(mode, ScanMode::Sync { full: false });
        }
        let ran_sync = matches!(mode, ScanMode::Sync { .. });
        rt.status.lock().unwrap().busy = true;
        notify(&app, false);
        collect(&app, mode);
        rt.status.lock().unwrap().busy = false;
        notify(&app, true);
        if ran_sync {
            next_sync = Instant::now() + sync_interval(&rt);
        }
        let wait = next_sync.saturating_duration_since(Instant::now());
        let next = match rx.recv_timeout(wait) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout) => ScanMode::Sync { full: false },
            Err(_) => return,
        };
        mode = rx.try_iter().fold(next, merge_mode);
    }
}

#[tauri::command]
fn info(app: AppHandle) -> Value {
    let rt = app.state::<Runtime>();
    json!({
        "config": rt.cfg(),
        "status": &*rt.status.lock().unwrap(),
        "autostart": desktop::enabled(&app)
    })
}
#[tauri::command]
fn scan(app: AppHandle, full: bool) {
    enqueue(&app, ScanMode::Sync { full })
}
#[tauri::command]
fn action(app: AppHandle, name: String) -> Result<(), String> {
    match name.as_str() {
        "show" => {
            desktop::show_widget(&app);
            Ok(())
        }
        "hide" => {
            desktop::hide_widget(&app);
            Ok(())
        }
        "toggle" => {
            desktop::toggle_widget(&app);
            Ok(())
        }
        "compact" => desktop::set_compact(&app, true),
        "expand" => desktop::set_compact(&app, false),
        "pin" => desktop::toggle_bool(&app, |c| c.top = !c.top),
        "show_on_start" => desktop::toggle_bool(&app, |c| c.show_on_start = !c.show_on_start),
        "reset" => desktop::restore(&app, true).map(|_| desktop::remember(&app)),
        "autostart" => desktop::autostart(&app, !desktop::enabled(&app)),
        "quit" => {
            desktop::quit(&app);
            Ok(())
        }
        _ => Err(anyhow::anyhow!("未知操作")),
    }
    .map_err(|e| e.to_string())
}
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "后台任务失败".to_owned())?
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn configure(app: AppHandle, config: Config, token: String) -> Result<(), String> {
    blocking(move || {
        let previous = app.state::<Runtime>().cfg();
        let rescan = previous.minutes != config.minutes
            || previous.server != config.server
            || previous.env != config.env
            || previous.extra_dirs != config.extra_dirs
            || !token.is_empty();
        let rewatch_needed = previous.extra_dirs != config.extra_dirs;
        let turned_auto_rate = !previous.auto_rate && config.auto_rate;
        let cleared_server = config.server.is_empty();
        config::save(&app, config, &token)?;
        if cleared_server {
            let rt = app.state::<Runtime>();
            let mut s = rt.status.lock().unwrap();
            s.sync_error.clear();
            s.recompute_error();
        }
        if rewatch_needed {
            let _ = app.state::<Runtime>().rewatch.send(());
        }
        if rescan {
            enqueue(&app, ScanMode::Sync { full: false });
        }
        if turned_auto_rate {
            let handle = app.clone();
            std::thread::spawn(move || {
                let _ = fetch_and_apply_rate(&handle, false);
            });
        }
        Ok(())
    })
    .await
}
#[tauri::command]
async fn refresh_rate(app: AppHandle) -> Result<Value, String> {
    blocking(move || {
        let (rate, source) = fetch_and_apply_rate(&app, true)?;
        Ok(json!({ "rate": rate, "source": source }))
    })
    .await
}
#[tauri::command]
async fn test_connection(server: String, token: String) -> Result<(), String> {
    blocking(move || {
        let client = config::remote(&server, &token)?;
        client.health()?;
        client.summary("24h", "all", "all", false)?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn report(
    app: AppHandle,
    range: String,
    env: String,
    provider: String,
    refresh: bool,
) -> Result<Value, String> {
    blocking(move || {
        let rt = app.state::<Runtime>();
        let cfg = rt.cfg();
        if env == cfg.env {
            let rows = rt.rows.read().unwrap().clone();
            summary(&rows, &range, &env, &provider, Utc::now())
        } else {
            config::remote(&cfg.server, "")?.summary(&range, &env, &provider, refresh)
        }
    })
    .await
}

fn main() {
    // Cap tokscale-core's background Rayon pool so scans stay gentle on desktop CPUs.
    let _ = rayon::ThreadPoolBuilder::new().num_threads(2).build_global();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show_widget(app)
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--autostart")
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            info,
            scan,
            action,
            configure,
            refresh_rate,
            test_connection,
            report
        ])
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            fs::create_dir_all(&dir)?;
            let config_path = dir.join("config.json");
            let mut cfg: Config = if config_path.try_exists()? {
                serde_json::from_slice(&fs::read(config_path)?)?
            } else {
                Config::default()
            };
            cfg.migrate();
            let (tx, rx) = mpsc::channel();
            let (moved, geometry_events) = mpsc::channel();
            let (rewatch_tx, rewatch_rx) = mpsc::channel();
            app.manage(Runtime {
                moved,
                rewatch: rewatch_tx,
                dir,
                config: Mutex::new(cfg.clone()),
                rows: Default::default(),
                status: Default::default(),
                watched_roots: Default::default(),
                tx,
                hide_gen: AtomicU64::new(0),
                quitting: AtomicBool::new(false),
            });
            let handle = app.handle();
            desktop::tray(handle)?;
            if cfg.show_on_start {
                desktop::show_widget(handle);
            }
            let geometry_app = handle.clone();
            std::thread::spawn(move || {
                while geometry_events.recv().is_ok() {
                    while geometry_events
                        .recv_timeout(Duration::from_millis(300))
                        .is_ok()
                    {}
                    desktop::remember(&geometry_app);
                }
            });
            let prices_app = handle.clone();
            std::thread::spawn(move || loop {
                let rt = prices_app.state::<Runtime>();
                if tokenmeter_core::refresh_prices(&rt.dir).is_ok() {
                    notify(&prices_app, true);
                }
                std::thread::sleep(Duration::from_secs(6 * 3600));
            });
            let rate_app = handle.clone();
            std::thread::spawn(move || loop {
                if rate_app.state::<Runtime>().cfg().auto_rate {
                    let _ = fetch_and_apply_rate(&rate_app, false);
                }
                std::thread::sleep(Duration::from_secs(6 * 3600));
            });
            let watch_app = handle.clone();
            std::thread::spawn(move || watch_loop(watch_app, rewatch_rx));
            let handle = handle.clone();
            std::thread::spawn(move || worker(handle, rx));
            Ok(())
        })
        .on_window_event(|w, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                desktop::hide_widget(w.app_handle());
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                if w.is_visible().unwrap_or(false) {
                    if let Some(rt) = w.try_state::<Runtime>() {
                        let _ = rt.moved.send(());
                    }
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("TokenMeter build failed")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, code, .. } = event {
                let quitting = app
                    .try_state::<Runtime>()
                    .is_some_and(|rt| rt.quitting.load(Ordering::SeqCst));
                if !quitting && code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
