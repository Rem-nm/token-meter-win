use super::*;
use serde::Deserialize;
use std::sync::atomic::Ordering;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    LogicalSize, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_autostart::ManagerExt;

const DEFAULT_W: f64 = 392.0;
const DEFAULT_H: f64 = 600.0;
const COMPACT_W: f64 = 340.0;
const COMPACT_H: f64 = 128.0;
const IDLE_DESTROY_SECS: u64 = 15;

// Keep wry defaults (msWebOOUI, msPdfOOUI, msSmartScreenProtection) while disabling
// unused Chromium subsystems to trim WebView2 working set when the widget is open.
const WEBVIEW_ARGS: &str = "--disable-background-networking --disable-default-apps --disable-extensions --disable-sync --disable-component-update --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msEdgeMouseGesture,Translate,BackForwardCache --js-flags=--max-old-space-size=96";

#[derive(Serialize, Deserialize, Default, Clone)]
struct Geometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    expanded_w: u32,
    #[serde(default)]
    expanded_h: u32,
}

struct TrayChecks {
    auto: CheckMenuItem<tauri::Wry>,
    top: CheckMenuItem<tauri::Wry>,
    show_on_start: CheckMenuItem<tauri::Wry>,
}

fn load_geometry(app: &AppHandle) -> Option<Geometry> {
    let path = app.state::<Runtime>().dir.join("widget.json");
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn ensure_widget(app: &AppHandle) -> Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window("widget") {
        return Ok(w);
    }
    let cfg = app.state::<Runtime>().cfg();
    let w = WebviewWindowBuilder::new(app, "widget", WebviewUrl::App("index.html".into()))
        .title("TokenMeter")
        .inner_size(DEFAULT_W, DEFAULT_H)
        .min_inner_size(300.0, 112.0)
        .transparent(true)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(true)
        .shadow(false)
        .center()
        .visible(false)
        .additional_browser_args(WEBVIEW_ARGS)
        .build()
        .context("无法创建浮窗")?;
    let _ = restore(app, false);
    let _ = apply_widget_style(app, &cfg);
    Ok(w)
}

pub fn show_widget(app: &AppHandle) {
    let rt = app.state::<Runtime>();
    // Cancel any pending idle WebView2 destruction timer.
    rt.hide_gen.fetch_add(1, Ordering::SeqCst);
    if let Ok(w) = ensure_widget(app) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn hide_widget(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("widget") {
        remember(app);
        let _ = w.hide();
        let rt = app.state::<Runtime>();
        let gen = rt.hide_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(IDLE_DESTROY_SECS));
            let rt = handle.state::<Runtime>();
            if rt.hide_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if let Some(win) = handle.get_webview_window("widget") {
                if !win.is_visible().unwrap_or(false) {
                    let _ = win.destroy();
                }
            }
        });
    }
}

pub fn toggle_widget(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("widget") {
        if w.is_visible().unwrap_or(false) {
            hide_widget(app);
            return;
        }
    }
    show_widget(app);
}

pub fn apply_widget_style(app: &AppHandle, cfg: &Config) -> Result<()> {
    if let Some(w) = app.get_webview_window("widget") {
        w.set_always_on_top(cfg.top)?;
    }
    if let Some(checks) = app.try_state::<TrayChecks>() {
        let _ = checks.top.set_checked(cfg.top);
        let _ = checks.show_on_start.set_checked(cfg.show_on_start);
        let _ = checks.auto.set_checked(enabled(app));
    }
    Ok(())
}

pub fn set_compact(app: &AppHandle, compact: bool) -> Result<()> {
    let w = ensure_widget(app)?;
    let rt = app.state::<Runtime>();
    let prev = load_geometry(app).unwrap_or_default();
    if compact {
        remember(app);
        let scale = w.scale_factor().unwrap_or(1.0);
        let cur_w = w
            .outer_size()
            .map(|s| (s.width as f64 / scale).clamp(300.0, 420.0))
            .unwrap_or(COMPACT_W);
        w.set_size(LogicalSize::new(cur_w, COMPACT_H))?;
    } else if prev.expanded_w >= 300 && prev.expanded_h >= 280 {
        w.set_size(PhysicalSize::new(prev.expanded_w, prev.expanded_h))?;
    } else {
        w.set_size(LogicalSize::new(DEFAULT_W, DEFAULT_H))?;
    }
    {
        let mut cfg = rt.config.lock().unwrap();
        cfg.compact = compact;
        save_json(&rt.dir.join("config.json"), &*cfg)?;
    }
    notify(app, false);
    Ok(())
}

pub fn toggle_bool<F>(app: &AppHandle, mut f: F) -> Result<()>
where
    F: FnMut(&mut Config),
{
    let rt = app.state::<Runtime>();
    let next = {
        let mut cfg = rt.config.lock().unwrap();
        f(&mut cfg);
        save_json(&rt.dir.join("config.json"), &*cfg)?;
        cfg.clone()
    };
    apply_widget_style(app, &next)?;
    notify(app, false);
    Ok(())
}

pub fn restore(app: &AppHandle, reset: bool) -> Result<()> {
    let rt = app.state::<Runtime>();
    if reset {
        let _ = fs::remove_file(rt.dir.join("widget.json"));
        let mut cfg = rt.config.lock().unwrap();
        if cfg.compact {
            cfg.compact = false;
            let _ = save_json(&rt.dir.join("config.json"), &*cfg);
        }
    }
    let Some(w) = app.get_webview_window("widget") else {
        return Ok(());
    };
    if !reset {
        if let Some(g) = load_geometry(app) {
            if g.width >= 260
                && g.height >= 100
                && w.monitor_from_point(g.x as f64 + 80., g.y as f64 + 30.)?
                    .is_some()
            {
                w.set_size(PhysicalSize::new(g.width, g.height))?;
                w.set_position(PhysicalPosition::new(g.x, g.y))?;
                return Ok(());
            }
        }
    }
    let compact = rt.cfg().compact;
    if compact {
        w.set_size(LogicalSize::new(COMPACT_W, COMPACT_H))?;
    } else {
        w.set_size(LogicalSize::new(DEFAULT_W, DEFAULT_H))?;
    }
    w.center()?;
    if reset {
        notify(app, false);
    }
    Ok(())
}

pub fn remember(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else {
        return;
    };
    let Ok(p) = w.outer_position() else {
        return;
    };
    let Ok(s) = w.outer_size() else {
        return;
    };
    if p.x <= -30000 || s.width < 260 || s.height < 100 {
        return;
    }
    let rt = app.state::<Runtime>();
    let compact = rt.cfg().compact;
    let prev = load_geometry(app).unwrap_or_default();
    let scale = w.scale_factor().unwrap_or(1.0);
    let logical_h = s.height as f64 / scale;
    let (expanded_w, expanded_h) = if !compact && logical_h >= 260.0 {
        (s.width, s.height)
    } else {
        (prev.expanded_w, prev.expanded_h)
    };
    let _ = save_json(
        &rt.dir.join("widget.json"),
        &Geometry {
            x: p.x,
            y: p.y,
            width: s.width,
            height: s.height,
            expanded_w,
            expanded_h,
        },
    );
}

pub fn autostart(app: &AppHandle, on: bool) -> Result<()> {
    let auto = app.autolaunch();
    let result = if on { auto.enable() } else { auto.disable() };
    if let Some(checks) = app.try_state::<TrayChecks>() {
        let _ = checks.auto.set_checked(auto.is_enabled().unwrap_or(false));
    }
    notify(app, false);
    result.map_err(|_| anyhow::anyhow!("开机自启设置失败，请检查注册表权限"))
}

pub fn enabled(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

pub fn quit(app: &AppHandle) {
    remember(app);
    app.state::<Runtime>()
        .quitting
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

pub fn tray(app: &AppHandle) -> Result<()> {
    let cfg = app.state::<Runtime>().cfg();
    let item = |id: &str, name: &str| MenuItem::with_id(app, id, name, true, None::<&str>);
    let sep = || PredefinedMenuItem::separator(app);
    let auto = CheckMenuItem::with_id(app, "auto", "开机自启", true, enabled(app), None::<&str>)?;
    let show_on_start = CheckMenuItem::with_id(
        app,
        "show_on_start",
        "启动时自动显示浮窗",
        true,
        cfg.show_on_start,
        None::<&str>,
    )?;
    let top = CheckMenuItem::with_id(app, "top", "浮窗置顶", true, cfg.top, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &item("toggle", "显示 / 隐藏浮窗")?,
            &item("sync", "立即刷新并同步")?,
            &sep()?,
            &auto,
            &show_on_start,
            &top,
            &sep()?,
            &item("reset", "重置浮窗位置与大小")?,
            &item("quit", "退出 TokenMeter")?,
        ],
    )?;
    app.manage(TrayChecks {
        auto,
        top,
        show_on_start,
    });
    TrayIconBuilder::with_id("meter")
        .icon(app.default_window_icon().context("missing icon")?.clone())
        .tooltip("TokenMeter")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                toggle_widget(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let result = match event.id().as_ref() {
                "toggle" => {
                    toggle_widget(app);
                    Ok(())
                }
                "sync" => {
                    enqueue(app, ScanMode::Sync { full: false });
                    Ok(())
                }
                "auto" => autostart(app, !enabled(app)),
                "show_on_start" => toggle_bool(app, |c| c.show_on_start = !c.show_on_start),
                "top" => toggle_bool(app, |c| c.top = !c.top),
                "reset" => restore(app, true).map(|_| {
                    show_widget(app);
                    remember(app);
                }),
                "quit" => {
                    quit(app);
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(e) = result {
                log(app, e.to_string());
                notify(app, false);
            }
        })
        .build(app)?;
    Ok(())
}
