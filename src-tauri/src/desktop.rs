use super::*;
use serde::Deserialize;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    LogicalSize, PhysicalPosition, PhysicalSize,
};
use tauri_plugin_autostart::ManagerExt;

pub fn main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn apply_widget(app: &AppHandle, cfg: &Config) -> Result<()> {
    let w = app.get_webview_window("widget").context("小组件不可用")?;
    w.set_always_on_top(cfg.top)?;
    if cfg.widget {
        w.show()?;
    } else {
        w.hide()?;
    }
    Ok(())
}
pub fn widget_visible(app: &AppHandle, visible: bool) -> Result<()> {
    let rt = app.state::<Runtime>();
    let mut cfg = rt.config.lock().unwrap();
    cfg.widget = visible;
    save_json(&rt.dir.join("config.json"), &*cfg)?;
    let next = cfg.clone();
    drop(cfg);
    apply_widget(app, &next)?;
    notify(app, false);
    Ok(())
}
#[derive(Serialize, Deserialize, PartialEq)]
struct Geometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}
pub fn restore(app: &AppHandle, reset: bool) -> Result<()> {
    let w = app.get_webview_window("widget").context("小组件不可用")?;
    let path = app.state::<Runtime>().dir.join("widget.json");
    if !reset {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(g) = serde_json::from_slice::<Geometry>(&bytes) {
                if w.monitor_from_point(g.x as f64 + 100., g.y as f64 + 30.)?
                    .is_some()
                {
                    w.set_size(PhysicalSize::new(g.width, g.height))?;
                    w.set_position(PhysicalPosition::new(g.x, g.y))?;
                    return Ok(());
                }
            }
        }
    }
    w.set_size(LogicalSize::new(330., 444.))?;
    w.center()?;
    Ok(())
}
pub fn remember(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else {
        return;
    };
    if let (Ok(p), Ok(s)) = (w.outer_position(), w.outer_size()) {
        if p.x > -30000 && s.width > 0 && s.height > 0 {
            let _ = save_json(
                &app.state::<Runtime>().dir.join("widget.json"),
                &Geometry {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                },
            );
        }
    }
}
type AutoItem = CheckMenuItem<tauri::Wry>;
pub fn autostart(app: &AppHandle, on: bool) -> Result<()> {
    let auto = app.autolaunch();
    let result = if on { auto.enable() } else { auto.disable() };
    app.state::<AutoItem>()
        .set_checked(auto.is_enabled().unwrap_or(false))?;
    notify(app, false);
    result.map_err(|_| anyhow::anyhow!("开机自启设置失败，请检查注册表权限"))
}
pub fn enabled(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}
pub fn tray(app: &AppHandle) -> Result<()> {
    let item = |id: &str, name: &str| MenuItem::with_id(app, id, name, true, None::<&str>);
    let auto = CheckMenuItem::with_id(app, "auto", "开机自启", true, enabled(app), None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "打开主看板")?,
            &item("widget", "显示/隐藏桌面小组件")?,
            &item("sync", "立即扫描并同步")?,
            &auto,
            &item("quit", "退出")?,
        ],
    )?;
    app.manage(auto);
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
                main_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let result = match event.id().as_ref() {
                "open" => {
                    main_window(app);
                    Ok(())
                }
                "widget" => {
                    let show = !app.state::<Runtime>().cfg().widget;
                    widget_visible(app, show)
                }
                "sync" => {
                    enqueue(app, false);
                    Ok(())
                }
                "auto" => autostart(app, !enabled(app)),
                "quit" => {
                    remember(app);
                    app.exit(0);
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
