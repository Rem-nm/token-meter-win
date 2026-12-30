use super::*;
use chrono::{DateTime, Datelike, Duration, FixedOffset, Timelike, Utc};
use serde_json::{json, Value};
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Pricing {
    usd_cny_rate: f64,
    models: BTreeMap<String, [f64; 4]>,
}
static PRICES: LazyLock<Pricing> =
    LazyLock::new(|| serde_json::from_str(include_str!("../pricing.json")).unwrap());
pub fn default_rate() -> f64 {
    PRICES.usd_cny_rate
}
pub(crate) fn rates(model: &str) -> [f64; 4] {
    if let Some(price) = pricing::lookup(model) {
        return price;
    }
    let name = model.rsplit('/').next().unwrap_or("").to_lowercase();
    PRICES
        .models
        .iter()
        .filter(|(k, _)| name.starts_with(k.as_str()))
        .max_by_key(|(k, _)| k.len())
        .map(|(_, v)| *v)
        .unwrap_or_default()
}
#[derive(Default, Serialize)]
struct Metric {
    tokens: u128,
    cost_usd: f64,
    requests: u128,
}
impl Metric {
    fn add(&mut self, c: &Counts, cost: f64) {
        self.tokens += c.tokens();
        self.cost_usd += cost;
        self.requests += c.requests as u128;
    }
    fn export(&self, total: f64) -> Value {
        let mut v = json!(self);
        v["share"] = json!(ratio(self.cost_usd, total));
        v
    }
}
fn ratio(v: f64, t: f64) -> f64 {
    if t > 0. {
        v / t
    } else {
        0.
    }
}
#[derive(Default, Serialize)]
struct Point {
    bucket: String,
    label: String,
    total_tokens: u128,
    total_cost_usd: f64,
    by_provider_tokens: BTreeMap<Provider, u128>,
    by_provider_cost_usd: BTreeMap<Provider, f64>,
}
type LocalTime = DateTime<FixedOffset>;
fn monday(t: LocalTime) -> LocalTime {
    t - Duration::days(t.weekday().num_days_from_monday() as i64)
}
fn axis(mut t: LocalTime, unit: &str, multi: bool) -> (String, String) {
    if unit == "hour" {
        return (
            t.to_utc().format("%Y-%m-%dT%H:00:00Z").to_string(),
            t.format("%H:00").to_string(),
        );
    }
    if unit == "month" {
        return (t.format("%Y-%m").to_string(), t.format("%Y/%m").to_string());
    }
    if unit == "week" {
        t = monday(t);
    }
    let fmt = if multi {
        "%Y/%-m/%-d"
    } else if unit == "week" {
        "%-m/%-d"
    } else {
        "%-m月%-d日"
    };
    (t.date_naive().to_string(), t.format(fmt).to_string())
}

/// Match the server's UTC+8 calendar. Hour keys remain UTC.
pub fn summary(
    rows: &[Bucket],
    range: &str,
    env: &str,
    provider: &str,
    now: DateTime<Utc>,
) -> Result<Value> {
    let zone = FixedOffset::east_opt(8 * 3600).unwrap();
    let current = now
        .with_timezone(&zone)
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    let today = current.with_hour(0).unwrap();
    let month = today.with_day(1).unwrap();
    let mut available = BTreeSet::new();
    let mut filtered = vec![];
    let (mut tokens, mut requests) = (0u128, 0u128);
    for b in rows {
        available.insert(b.key.provider.id());
        let t = b
            .key
            .bucket_hour
            .parse::<DateTime<Utc>>()?
            .with_timezone(&zone);
        if t <= current && (provider == "all" || provider == b.key.provider.id()) {
            tokens += b.counts.tokens();
            requests += b.counts.requests as u128;
            ensure!(
                tokens <= u64::MAX as u128 && requests <= u64::MAX as u128,
                "汇总超出可表示的整数范围"
            );
            filtered.push((t, b));
        }
    }
    let mut gran = "day";
    let start = match range {
        "24h" => {
            gran = "hour";
            current - Duration::hours(23)
        }
        "7d" => today - Duration::days(6),
        "30d" => today - Duration::days(29),
        "90d" => today - Duration::days(89),
        "all" => {
            let first = filtered
                .iter()
                .map(|(t, _)| *t)
                .min()
                .unwrap_or(today - Duration::days(29))
                .with_hour(0)
                .unwrap();
            gran = match (today - first).num_days() + 1 {
                0..=180 => "day",
                181..=730 => "week",
                _ => "month",
            };
            first
        }
        _ => anyhow::bail!("无效时段"),
    };
    let multi = if gran == "week" {
        monday(start).year() != monday(today).year()
    } else {
        range == "all" && start.year() != today.year()
    };
    let heat_start = (today - Duration::days(364)).min(start);
    let mut heat: BTreeMap<_, Metric> = (0..=(today - heat_start).num_days())
        .map(|i| {
            (
                (heat_start + Duration::days(i)).date_naive(),
                Metric::default(),
            )
        })
        .collect();
    let mut series = BTreeMap::new();
    let mut t = start;
    while t <= current {
        let (bucket, label) = axis(t, gran, multi);
        series.entry(bucket.clone()).or_insert_with(|| Point {
            bucket,
            label,
            ..Default::default()
        });
        t += if gran == "hour" {
            Duration::hours(1)
        } else {
            Duration::days(1)
        };
    }
    let mut sessions: BTreeMap<&Provider, BTreeSet<&String>> = BTreeMap::new();
    let mut models = BTreeMap::<_, Metric>::new();
    let mut days = BTreeMap::<_, Metric>::new();
    let mut providers = BTreeMap::<_, Metric>::new();
    let [mut daily, mut monthly, mut total] = std::array::from_fn(|_| Metric::default());
    let mut saved = 0.;
    let mut model_rates = BTreeMap::new();
    let mut breakdown = [0u128; 5];
    for (time, b) in filtered {
        if time < heat_start {
            continue;
        }
        let p = &b.key.provider;
        let c = &b.counts;
        let [base, read, write, out] = *model_rates
            .entry(&b.key.model)
            .or_insert_with(|| rates(&b.key.model));
        let cost = (c.uncached_input as f64 * base
            + c.cache_read as f64 * read
            + c.cache_write as f64 * write
            + (c.reasoning_output + c.other_output) as f64 * out)
            / 1e6;
        if time >= today {
            daily.add(c, cost);
        }
        if time >= month {
            monthly.add(c, cost);
        }
        let date = time.date_naive();
        heat.entry(date).or_default().add(c, cost);
        if time < start {
            continue;
        }
        let point = series.get_mut(&axis(time, gran, multi).0).unwrap();
        point.total_tokens += c.tokens();
        point.total_cost_usd += cost;
        *point.by_provider_tokens.entry(p.clone()).or_default() += c.tokens();
        *point.by_provider_cost_usd.entry(p.clone()).or_default() += cost;
        sessions.entry(p).or_default().extend(&c.session_ids);
        total.add(c, cost);
        providers.entry(p).or_default().add(c, cost);
        models.entry((p, &b.key.model)).or_default().add(c, cost);
        days.entry(date).or_default().add(c, cost);
        saved += c.cache_read as f64 * (base - read).max(0.) / 1e6;
        for (sum, n) in breakdown.iter_mut().zip(c.fields()) {
            *sum += n as u128;
        }
    }
    let [base, read, write, reason, other] = breakdown;
    let mut ranked: Vec<_> = providers.into_iter().collect();
    ranked.sort_by_key(|(_, m)| std::cmp::Reverse(m.tokens));
    let mut models: Vec<_> = models.into_iter().collect();
    models.sort_by(|a, b| b.1.cost_usd.total_cmp(&a.1.cost_usd));
    let providers: Vec<_> = ranked
        .into_iter()
        .map(|(p, m)| {
            json!({"id":p,"name":p.display_name(),"sessions":sessions[p].len(),
        "tokens":m.tokens,"share":ratio(m.tokens as f64,total.tokens as f64),"cost_usd":m.cost_usd})
        })
        .collect();
    let by_model: Vec<_> = models
        .into_iter()
        .map(|((p, name), m)| {
            let mut v = m.export(total.cost_usd);
            v["model"] = json!(name);
            v["provider"] = json!(p);
            v
        })
        .collect();
    let by_day: Vec<_> = days
        .into_iter()
        .rev()
        .map(|(day, m)| {
            let mut v = m.export(total.cost_usd);
            v["day"] = json!(day);
            v
        })
        .collect();
    let heatmap: Vec<_> = heat
        .into_iter()
        .map(|(day, m)| {
            let mut v = json!(m);
            v["day"] = json!(day);
            v
        })
        .collect();
    Ok(json!({
        "generated_at":now.to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"range":range,"env":env,"provider":provider,
        "currency":"USD","usd_cny_rate":default_rate(),
        "filters":{"envs":["all",env],"providers":std::iter::once("all").chain(available).collect::<Vec<_>>()},
        "headline":{"total_tokens":total.tokens,"total_cost_usd":total.cost_usd,"session_count":sessions.values().map(BTreeSet::len).sum::<usize>(),
            "providers":providers},
        "series":series.into_values().collect::<Vec<_>>(),"series_granularity":gran,"heatmap_days":heatmap,
        "totals":{"processed_tokens":total.tokens,"cached_input":read,"uncached_input":base,"output_tokens":reason+other,"cache_saved_usd":saved},
        "breakdown":{"input":base,"cache_read":read,"cache_write":write,"reasoning":reason,"other_output":other},
        "budget_metrics":{"today_tokens":daily.tokens,"today_cost_usd":daily.cost_usd,"month_tokens":monthly.tokens,"month_cost_usd":monthly.cost_usd},
        "by_model":by_model,"by_day":by_day
    }))
}
