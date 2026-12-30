#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod desktop;

use anyhow::{Context, Result};
use chrono::{Local, Utc};
use config::Config;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, RwLock},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tokenmeter_core::{live_rate, save_json, summary, Bucket, Provider, State};

struct Runtime {
    dir: PathBuf,
    config: Mutex<Config>,
    rows: RwLock<Arc<Vec<Bucket>>>,
    status: Mutex<Status>,
    tx: mpsc::Sender<bool>,
    moved: mpsc::Sender<()>,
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
    error: String,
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
fn enqueue(app: &AppHandle, full: bool) {
    let _ = app.state::<Runtime>().tx.send(full);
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

fn fetch_and_apply_rate(app: &AppHandle) -> Result<(f64, String)> {
    let (rate, source) = live_rate()?;
    let rt = app.state::<Runtime>();
    let mut cfg = rt.config.lock().unwrap();
    cfg.rate = rate;
    save_json(&rt.dir.join("config.json"), &*cfg)?;
    drop(cfg);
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

fn collect(app: &AppHandle, full: bool) -> Result<()> {
    let rt = app.state::<Runtime>();
    let cfg = rt.cfg();
    let home = app.path().home_dir()?;
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData/Roaming"));
    let extra: Vec<PathBuf> = if cfg.extra_codex_dir.trim().is_empty() {
        vec![]
    } else {
        vec![PathBuf::from(cfg.extra_codex_dir.trim())]
    };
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
        .scan_resilient(&home, &roaming, &extra, full)
        .context("日志读取失败，将在下次扫描重试")?;
    let mut scan_summary = format!(
        "Antigravity {} · Codex {} · Claude Code {} · DSH {}",
        report
            .discovered
            .get(&Provider::Antigravity)
            .copied()
            .unwrap_or(0),
        report.discovered.get(&Provider::Codex).copied().unwrap_or(0),
        report
            .discovered
            .get(&Provider::ClaudeCode)
            .copied()
            .unwrap_or(0),
        report.discovered.get(&Provider::Dsh).copied().unwrap_or(0),
    );
    if !report.skipped.is_empty() {
        scan_summary.push_str(&format!(" · 跳过 {} 个写入中/异常文件", report.skipped.len()));
    }
    let rows = report.rows;
    let metrics = summary(&rows, "24h", &cfg.env, "all", Utc::now())?["budget_metrics"].clone();
    let count = rows.len();
    *rt.rows.write().unwrap() = Arc::new(rows);
    {
        let mut s = rt.status.lock().unwrap();
        s.last_scan = clock();
        s.scan_summary = scan_summary.clone();
    }
    tooltip(app, &metrics);
    notify(app, true);
    save_json(&path, &state).context("无法保存扫描状态")?;
    if cfg.server.is_empty() {
        log(
            app,
            format!("本机扫描完成 · {count} 个小时分组（{scan_summary}）"),
        );
    } else {
        let remote = config::remote(&cfg.server, "")?;
        let n = state.upload(&path, &cfg.server, &cfg.env, full, |body, n| {
            remote.ingest(body, n)
        })?;
        rt.status.lock().unwrap().last_sync = clock();
        tooltip(app, &metrics);
        log(
            app,
            format!("同步完成 · 更新 {n} 个分组（{scan_summary}）"),
        );
    }
    Ok(())
}
fn worker(app: AppHandle, rx: mpsc::Receiver<bool>) {
    let rt = app.state::<Runtime>();
    let mut full = false;
    loop {
        rt.status.lock().unwrap().busy = true;
        notify(&app, false);
        let result = collect(&app, full);
        let error = result.err().map(|e| e.to_string()).unwrap_or_default();
        if !error.is_empty() {
            log(&app, error.clone());
        }
        {
            let mut s = rt.status.lock().unwrap();
            s.busy = false;
            s.error = error;
        }
        notify(&app, true);
        full = match rx.recv_timeout(Duration::from_secs(rt.cfg().minutes.clamp(1, 1440) * 60)) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            Err(_) => return,
        };
        for request in rx.try_iter() {
            full |= request;
        }
    }
}

#[tauri::command]
fn info(app: AppHandle) -> Value {
    let rt = app.state::<Runtime>();
    json!({"config":rt.cfg(),"status":&*rt.status.lock().unwrap(),"autostart":desktop::enabled(&app)})
}
#[tauri::command]
fn scan(app: AppHandle, full: bool) {
    enqueue(&app, full)
}
#[tauri::command]
fn action(app: AppHandle, name: String) -> Result<(), String> {
    match name.as_str() {
        "open" => {
            desktop::main_window(&app);
            Ok(())
        }
        "hide" => desktop::widget_visible(&app, false),
        "show" => desktop::widget_visible(&app, true),
        "reset" => desktop::restore(&app, true).map(|_| desktop::remember(&app)),
        "autostart" => desktop::autostart(&app, !desktop::enabled(&app)),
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
            || previous.extra_codex_dir != config.extra_codex_dir
            || !token.is_empty();
        let turned_auto_rate = !previous.auto_rate && config.auto_rate;
        config::save(&app, config, &token)?;
        if rescan {
            enqueue(&app, false);
        }
        if turned_auto_rate {
            let handle = app.clone();
            std::thread::spawn(move || {
                let _ = fetch_and_apply_rate(&handle);
            });
        }
        Ok(())
    })
    .await
}
#[tauri::command]
async fn refresh_rate(app: AppHandle) -> Result<Value, String> {
    blocking(move || {
        let (rate, source) = fetch_and_apply_rate(&app)?;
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
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::main_window(app)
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
            let cfg: Config = if config_path.try_exists()? {
                serde_json::from_slice(&fs::read(config_path)?)?
            } else {
                Config::default()
            };
            let (tx, rx) = mpsc::channel();
            let (moved, geometry_events) = mpsc::channel();
            app.manage(Runtime {
                moved,
                dir,
                config: Mutex::new(cfg.clone()),
                rows: Default::default(),
                status: Default::default(),
                tx,
            });
            let handle = app.handle();
            desktop::tray(handle)?;
            desktop::restore(handle, false)?;
            desktop::apply_widget(handle, &cfg)?;
            if !std::env::args_os().any(|arg| arg == "--autostart") {
                desktop::main_window(handle);
            }
            let geometry_app = handle.clone();
            // Coalesce resize and move events so dragging never blocks on a disk flush.
            std::thread::spawn(move || {
                while geometry_events.recv().is_ok() {
                    while geometry_events
                        .recv_timeout(Duration::from_millis(300))
                        .is_ok()
                    {}
                    desktop::remember(&geometry_app);
                }
            });
            let rate_app = handle.clone();
            std::thread::spawn(move || loop {
                if rate_app.state::<Runtime>().cfg().auto_rate {
                    let _ = fetch_and_apply_rate(&rate_app);
                }
                std::thread::sleep(Duration::from_secs(6 * 3600));
            });
            let handle = handle.clone();
            std::thread::spawn(move || worker(handle, rx));
            Ok(())
        })
        .on_window_event(|w, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if w.label() == "widget" {
                    let _ = desktop::widget_visible(w.app_handle(), false);
                } else {
                    let _ = w.hide();
                }
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_)
                if w.label() == "widget" && w.is_visible().unwrap_or(false) =>
            {
                if let Some(rt) = w.try_state::<Runtime>() {
                    let _ = rt.moved.send(());
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("TokenMeter startup failed");
}
