use super::*;
use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
};
use serde_json::Value;
use std::{io::Read, time::Duration};
use url::{Host, Url};

pub const MAX_BATCH: usize = 500;
pub const MAX_BODY: usize = 4 * 1024 * 1024;
pub fn batches(env: &str, rows: &[Bucket]) -> Result<Vec<(Vec<u8>, usize)>> {
    ensure!(valid_name(env), "无效环境名");
    let prefix = format!("{{\"env\":{},\"buckets\":[", serde_json::to_string(env)?).into_bytes();
    let mut batch = prefix.clone();
    let mut n = 0;
    let mut out = vec![];
    for b in rows {
        ensure!(b.counts.session_ids.len() <= 1000, "单小时会话数超过 1000");
        let item = serde_json::to_vec(b)?;
        ensure!(
            prefix.len() + item.len() + 2 <= MAX_BODY,
            "单条数据超过 4 MiB"
        );
        if n == MAX_BATCH || (n > 0 && batch.len() + item.len() + 3 > MAX_BODY) {
            batch.extend(b"]}");
            out.push((batch, n));
            batch = prefix.clone();
            n = 0;
        }
        if n != 0 {
            batch.push(b',');
        }
        batch.extend(item);
        n += 1;
    }
    if n != 0 {
        batch.extend(b"]}");
        out.push((batch, n));
    }
    Ok(out)
}

pub fn endpoint(raw: &str) -> Result<String> {
    ensure!(
        printable(raw) && !raw.contains(['\\', ' ', '?', '#']),
        "无效服务器地址"
    );
    let authority = raw
        .split_once("://")
        .map(|(_, tail)| tail.split('/').next().unwrap_or_default())
        .unwrap_or_default();
    ensure!(
        !authority.is_empty() && !authority.contains(['@', '%']),
        "服务器地址不能包含凭据或转义主机名"
    );
    let u = Url::parse(raw)?;
    ensure!(
        u.port() != Some(0) && u.username().is_empty() && u.password().is_none(),
        "无效服务器地址"
    );
    let private = match u.host() {
        Some(Host::Domain(d)) => {
            let h = d.trim_end_matches('.');
            h == "localhost" || h.ends_with(".ts.net")
        }
        Some(Host::Ipv4(ip)) => {
            ip.is_private()
                || ip.is_loopback()
                || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
        }
        Some(Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        None => false,
    };
    ensure!(
        u.scheme() == "https" || (private && u.scheme() == "http"),
        "公网服务器必须使用 HTTPS"
    );
    Ok(u.as_str().trim_end_matches('/').into())
}

pub struct Remote {
    base: String,
    client: Client,
    token: String,
}
fn decode(response: Response, limit: u64) -> Result<Value> {
    ensure!(
        response.status() == 200,
        "服务器返回 HTTP {}",
        response.status()
    );
    let mut data = vec![];
    response.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "服务器响应过大");
    serde_json::from_slice(&data).map_err(|_| anyhow::anyhow!("无效的服务器响应"))
}
impl Remote {
    pub fn new(url: &str, token: &str) -> Result<Self> {
        ensure!(
            !token.trim().is_empty() && token.is_ascii() && printable(token),
            "请输入有效的 API Token"
        );
        Ok(Self {
            base: endpoint(url)?,
            client: Client::builder()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(25))
                .build()?,
            token: token.to_owned(),
        })
    }
    pub fn health(&self) -> Result<()> {
        let r = self
            .client
            .get(format!("{}/api/v1/health", self.base))
            .send()
            .map_err(|e| e.without_url())?;
        ensure!(decode(r, 65536)?["status"] == "ok", "服务健康检查失败");
        Ok(())
    }
    pub fn ingest(&self, bytes: Vec<u8>, n: usize) -> Result<()> {
        let r = self
            .client
            .post(format!("{}/api/v1/ingest", self.base))
            .bearer_auth(&self.token)
            .header("Content-Type", "application/json")
            .body(bytes)
            .send()
            .map_err(|e| e.without_url())?;
        let ack = decode(r, 65536)?;
        ensure!(
            ack["status"] == "ok" && ack["upserted"] == n,
            "服务器未确认全部数据"
        );
        Ok(())
    }
    pub fn summary(&self, range: &str, env: &str, provider: &str, refresh: bool) -> Result<Value> {
        let r = self
            .client
            .get(format!("{}/api/v1/summary", self.base))
            .bearer_auth(&self.token)
            .query(&[
                ("range", range),
                ("env", env),
                ("provider", provider),
                ("refresh", if refresh { "1" } else { "0" }),
            ])
            .send()
            .map_err(|e| e.without_url())?;
        let s = decode(r, 32 * 1024 * 1024)?;
        ensure!(
            s["headline"]["total_tokens"].is_number()
                && s["headline"]["providers"].is_array()
                && s["filters"]["envs"].is_array()
                && s["by_model"].is_array()
                && s["by_day"].is_array()
                && s["totals"]["cached_input"].is_number()
                && s["breakdown"].is_object()
                && s["usd_cny_rate"].as_f64().is_some_and(|r| r > 0.)
                && s["series"].is_array()
                && s["heatmap_days"].is_array()
                && s["budget_metrics"].is_object(),
            "服务器摘要格式不兼容"
        );
        Ok(s)
    }
}
