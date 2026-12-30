export type Config = {
  server: string;
  env: string;
  minutes: number;
  daily: number;
  monthly: number;
  rate: number;
  auto_rate: boolean;
  extra_codex_dir: string;
  currency: string;
  theme: string;
  widget: boolean;
  top: boolean;
  opacity: number;
};
export const defaults: Config = {
  server: "",
  env: "win-pc",
  minutes: 5,
  daily: 0,
  monthly: 0,
  rate: 7.25,
  auto_rate: true,
  extra_codex_dir: "",
  currency: "USD",
  theme: "system",
  widget: false,
  top: true,
  opacity: 0.96,
};
export type Info = {
  config: Config;
  autostart: boolean;
  status: {
    busy: boolean;
    last_scan: string;
    last_sync: string;
    rate_source: string;
    rate_updated: string;
    scan_summary: string;
    error: string;
    logs: string[];
  };
};
export type Metric = { tokens: number; cost_usd: number; requests: number };
export type Day = Metric & { day: string };
export type Model = Metric & { model: string; provider: string };
export type Provider = {
  id: string;
  name: string;
  sessions: number;
  tokens: number;
  cost_usd: number;
};
export type Summary = {
  generated_at: string;
  env: string;
  provider: string;
  usd_cny_rate: number;
  filters: { envs: string[]; providers: string[] };
  headline: {
    total_tokens: number;
    total_cost_usd: number;
    session_count: number;
    providers: Provider[];
  };
  series: {
    bucket: string;
    label: string;
    total_tokens: number;
    total_cost_usd: number;
  }[];
  series_granularity: string;
  heatmap_days: Day[];
  by_model: Model[];
  by_day: Day[];
  totals: {
    processed_tokens: number;
    cached_input: number;
    uncached_input: number;
    output_tokens: number;
    cache_saved_usd: number;
  };
  breakdown: Record<string, number>;
  budget_metrics: {
    today_tokens: number;
    today_cost_usd: number;
    month_tokens: number;
    month_cost_usd: number;
  };
};
export const colors: Record<string, string> = {
  codex: "var(--ink)",
  antigravity: "#8570ed",
  claude_code: "#e87242",
  dsh: "#3982e8",
};
export const color = (id: string) => colors[id] || "#229970";
export const ranges = {
  "24h": "24时",
  "7d": "7天",
  "30d": "30天",
  "90d": "90天",
  all: "全部",
};
export const names: Record<string, string> = {
  codex: "Codex",
  claude_code: "Claude Code",
  antigravity: "Antigravity",
  dsh: "DSH",
};
export const short = (n: number) =>
  n >= 1e9
    ? (n / 1e9).toFixed(2) + "B"
    : n >= 1e6
      ? (n / 1e6).toFixed(2) + "M"
      : n >= 1000
        ? (n / 1000).toFixed(1) + "K"
        : n.toLocaleString("en-US");
export const percent = (n: number) => ((n || 0) * 100).toFixed(1) + "%";
export function format(cfg: Config, rate: number, cost: boolean) {
  const cny = cfg.currency === "CNY",
    factor = cny ? rate : 1,
    symbol = cny ? "¥" : "$";
  const money = (usd: number) =>
    symbol +
    (usd * factor).toLocaleString("en-US", {
      minimumFractionDigits: 2,
      maximumFractionDigits: Math.abs(usd * factor) < 0.01 && usd !== 0 ? 5 : 2,
    });
  const value = (r: { tokens: number; cost_usd: number }) =>
    cost ? r.cost_usd : r.tokens;
  const amount = (n: number) => (cost ? money(n) : short(n));
  return { money, value, amount, symbol, factor, cost };
}
export type Format = ReturnType<typeof format>;
export const iso = (d: Date) => d.toISOString().slice(0, 10);
export const step = (d: Date, n: number) =>
  new Date(d.getTime() + n * 86400000);

// A deterministic sandbox. Nothing here is passed to the ingestion command.
export function preview(range: string, selected: string, env: string): Summary {
  const now = new Date(),
    today = new Date(now.getTime() + 8 * 3600000),
    end = iso(today);
  const ids = Object.keys(names).filter(
    (p) => selected === "all" || p === selected,
  );
  const spec: Record<string, [number, number, string]> = {
    codex: [0.46, 1.8, "gpt-6"],
    claude_code: [0.28, 3.8, "claude-sonnet"],
    antigravity: [0.19, 1.5, "gemini-4-neon"],
    dsh: [0.07, 0.42, "deepseek-v4"],
  };
  const factor = env === "all" ? 1.5 : env === "demo-lab" ? 0.5 : 1;
  const daily = Array.from({ length: 480 }, (_, i) => {
    const date = step(today, i - 479),
      day = iso(date);
    const parts = ids.map((id) => {
      const j = Object.keys(names).indexOf(id);
      const wave =
        0.56 +
        Math.sin(i * 1.52 + j) * 0.23 +
        Math.cos(i * 0.55 - j) * 0.16 +
        Math.sin(i * 4.3) * 0.17;
      const tokens =
        i < 470 && i % 11 === 0
          ? 0
          : Math.round(factor * spec[id][0] * 4500000 * Math.max(0.09, wave));
      return {
        id,
        tokens,
        cost_usd: (tokens * spec[id][1]) / 1e6,
        requests: Math.round(tokens / 6500),
      };
    });
    return { day, parts, ...sum(parts) };
  });
  const hourly = range === "24h";
  const visible = hourly
    ? Array.from({ length: 24 }, (_, i) => {
        const d = new Date(today.getTime() - (23 - i) * 3600000);
        const source = daily[iso(d) === end ? 479 : 478];
        const parts = source.parts.map((r) => {
          const scale =
            (1 + Math.sin(i * 1.52) * 0.64 + Math.cos(i * 0.8) * 0.21) / 24;
          const tokens = Math.round(r.tokens * scale);
          return {
            ...r,
            tokens,
            requests: Math.round(r.requests * scale),
            cost_usd: (tokens * spec[r.id][1]) / 1e6,
          };
        });
        return { day: source.day, parts, ...sum(parts) };
      })
    : daily.slice(range === "all" ? 0 : -parseInt(range));
  const days: Day[] = [],
    series: Summary["series"] = [];
  visible.forEach((v, i) => {
    const point = days.at(-1);
    if (point?.day === v.day) Object.assign(point, sum([point, v]));
    else if (v.tokens) days.push({ day: v.day, ...sum([v]) });
    const date = new Date(v.day);
    const start =
      range === "all" ? step(date, -((date.getUTCDay() + 6) % 7)) : date;
    const bucket = hourly ? String(i) : iso(start);
    const label = hourly
      ? String((today.getUTCHours() + 1 + i) % 24).padStart(2, "0") + ":00"
      : bucket.slice(range === "all" ? 0 : 5).replaceAll("-", "/");
    if (series.at(-1)?.bucket !== bucket)
      series.push({ bucket, label, total_tokens: 0, total_cost_usd: 0 });
    series.at(-1)!.total_tokens += v.tokens;
    series.at(-1)!.total_cost_usd += v.cost_usd;
  });
  const by_model = ids.map((provider, i) => ({
    provider,
    model: spec[provider][2],
    ...sum(visible.map((r) => r.parts[i])),
  }));
  const providers = by_model.map((m) => ({
    ...m,
    id: m.provider,
    name: names[m.provider],
    sessions: Math.ceil(m.requests / 27),
  }));
  const { tokens: t, cost_usd } = sum(visible),
    read = Math.round(t * 0.634),
    base = Math.round(t * 0.192),
    write = Math.round(t * 0.043),
    reason = Math.round(t * 0.052);
  const last = daily[479],
    month = sum(daily.filter((d) => d.day.slice(0, 7) === end.slice(0, 7)));
  return {
    generated_at: now.toISOString(),
    env,
    provider: selected,
    usd_cny_rate: 7.25,
    filters: { envs: ["all", "demo-lab"], providers: Object.keys(names) },
    headline: {
      total_tokens: t,
      total_cost_usd: cost_usd,
      session_count: providers.reduce((a, b) => a + b.sessions, 0),
      providers,
    },
    series,
    series_granularity: hourly ? "hour" : range === "all" ? "week" : "day",
    heatmap_days: daily.slice(range === "all" ? 0 : -365),
    by_day: days.reverse(),
    by_model,
    totals: {
      processed_tokens: t,
      cached_input: read,
      uncached_input: base,
      output_tokens: t - base - read - write,
      cache_saved_usd: (read * 1.64) / 1e6,
    },
    breakdown: {
      input: base,
      cache_read: read,
      cache_write: write,
      reasoning: reason,
      other_output: t - base - read - write - reason,
    },
    budget_metrics: {
      today_tokens: last.tokens,
      today_cost_usd: last.cost_usd,
      month_tokens: month.tokens,
      month_cost_usd: month.cost_usd,
    },
  };
}
function sum(records: Metric[]): Metric {
  return records.reduce(
    (a, b) => ({
      tokens: a.tokens + b.tokens,
      cost_usd: a.cost_usd + b.cost_usd,
      requests: a.requests + b.requests,
    }),
    { tokens: 0, cost_usd: 0, requests: 0 },
  );
}

export function calendar(days: Day[], fmt: Format, year: string, weeks = 53) {
  const first = days[0]?.day,
    last = days.at(-1)?.day;
  if (!last) return;
  const stop = year && year < last.slice(0, 4) ? year + "-12-31" : last;
  const end = new Date(stop);
  const monday = (d: Date) => step(d, -((d.getUTCDay() + 6) % 7));
  const start = year
    ? monday(new Date(year + "-01-01"))
    : step(monday(end), -7 * (weeks - 1));
  const count = year
    ? 1 + Math.round((+monday(end) - +start) / 604800000)
    : weeks;
  const map = new Map(days.map((d) => [d.day, d]));
  const cells = Array.from({ length: count * 7 }, (_, i) => {
    const day = iso(step(start, i));
    if (day < first || day > stop || (year && !day.startsWith(year))) return;
    return map.get(day) ?? { day, tokens: 0, cost_usd: 0, requests: 0 };
  });
  const values = cells
    .flatMap((d) => (d && fmt.value(d) > 0 ? [fmt.value(d)] : []))
    .sort((a, b) => a - b);
  const thresholds = [1, 2, 3].map(
    (q) => values[Math.floor((values.length * q - 1) / 4)],
  );
  const level = (d: Day) =>
    fmt.value(d) > 0
      ? 1 + thresholds.filter((t) => fmt.value(d) > t).length
      : 0;
  let streak = 0;
  for (const d of cells) if (d) streak = fmt.value(d) > 0 ? streak + 1 : 0;
  return { cells, count, level, streak, start, stop, active: values.length };
}
