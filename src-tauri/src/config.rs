use crate::{desktop, notify, AppHandle, Manager, Runtime};
use anyhow::{anyhow, ensure, Result};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use tokenmeter_core::{default_rate, endpoint, save_json, valid_name, Remote};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub server: String,
    pub env: String,
    pub minutes: u64,
    pub daily: f64,
    pub monthly: f64,
    pub rate: f64,
    pub auto_rate: bool,
    #[serde(skip_serializing)]
    extra_codex_dir: String,
    pub extra_dirs: Vec<String>,
    pub daily_tokens: u64,
    pub monthly_tokens: u64,
    pub theme: String,
    pub currency: String,
    pub show_on_start: bool,
    pub compact: bool,
    pub top: bool,
    pub opacity: f64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            server: String::new(),
            env: "win-pc".into(),
            minutes: 5,
            daily: 0.,
            monthly: 0.,
            rate: default_rate(),
            auto_rate: true,
            extra_codex_dir: String::new(),
            extra_dirs: vec![],
            daily_tokens: 0,
            monthly_tokens: 0,
            theme: "system".into(),
            currency: "USD".into(),
            show_on_start: false,
            compact: false,
            top: true,
            opacity: 0.96,
        }
    }
}
impl Config {
    pub fn migrate(&mut self) {
        self.extra_dirs
            .push(std::mem::take(&mut self.extra_codex_dir));
        let mut seen = std::collections::BTreeSet::new();
        self.extra_dirs.retain_mut(|dir| {
            *dir = dir.trim().to_owned();
            !dir.is_empty() && seen.insert(dir.clone())
        });
    }
}
fn entry(server: &str) -> Result<Entry> {
    Entry::new(&format!("TokenMeter/{}", endpoint(server)?), "api_token")
        .map_err(|_| anyhow!("无法访问 Windows 凭据管理器"))
}
pub fn remote(server: &str, token: &str) -> Result<Remote> {
    if !token.is_empty() {
        return Remote::new(server, token);
    }
    let saved = entry(server)?
        .get_password()
        .map_err(|_| anyhow!("凭据不可用，请在设置中重新输入 API Token"))?;
    Remote::new(server, &saved)
}
pub fn save(app: &AppHandle, mut cfg: Config, token: &str) -> Result<()> {
    ensure!(valid_name(&cfg.env), "环境名无效，不能使用 all");
    ensure!(
        (1..=1440).contains(&cfg.minutes)
            && (0.4..=1.).contains(&cfg.opacity)
            && cfg.daily >= 0.
            && cfg.monthly >= 0.
            && cfg.rate > 0.,
        "请检查同步间隔、透明度、预算和汇率"
    );
    cfg.migrate();
    let runtime = app.state::<Runtime>();
    let mut current = runtime.config.lock().unwrap();
    if !cfg.server.is_empty() {
        cfg.server = endpoint(&cfg.server)?;
        if !token.is_empty() {
            Remote::new(&cfg.server, token)?;
            entry(&cfg.server)?
                .set_password(token)
                .map_err(|_| anyhow!("凭据管理器写入失败，未保存明文，请检查 Windows 凭据设置"))?;
        } else if current.server != cfg.server {
            remote(&cfg.server, "")?;
        }
    } else {
        ensure!(token.is_empty(), "请先填写服务器地址");
    }
    save_json(&runtime.dir.join("config.json"), &cfg)?;
    let previous = std::mem::replace(&mut *current, cfg.clone());
    drop(current);
    desktop::apply_widget_style(app, &cfg)?;
    notify(app, false);
    if !previous.server.is_empty() && previous.server != cfg.server {
        match entry(&previous.server)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => {
                return Err(anyhow!(
                    "已更新配置，旧凭据需在 Windows 凭据管理器中手动删除"
                ))
            }
        }
    }
    Ok(())
}
