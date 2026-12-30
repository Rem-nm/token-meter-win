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
  show_on_start: boolean;
  compact: boolean;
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
  show_on_start: false,
  compact: false,
  top: true,
  opacity: 0.96,
};

export type RootHit = {
  path: string;
  provider: string;
  files: number;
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
    scan_roots: RootHit[];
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

export function emptySummary(env: string, rate: number): Summary {
  return {
    generated_at: new Date().toISOString(),
    env,
    provider: "all",
    usd_cny_rate: rate,
    filters: { envs: ["all", env], providers: ["all"] },
    headline: {
      total_tokens: 0,
      total_cost_usd: 0,
      session_count: 0,
      providers: [],
    },
    series: [],
    series_granularity: "day",
    heatmap_days: [],
    by_model: [],
    by_day: [],
    totals: {
      processed_tokens: 0,
      cached_input: 0,
      uncached_input: 0,
      output_tokens: 0,
      cache_saved_usd: 0,
    },
    breakdown: {
      input: 0,
      cache_read: 0,
      cache_write: 0,
      reasoning: 0,
      other_output: 0,
    },
    budget_metrics: {
      today_tokens: 0,
      today_cost_usd: 0,
      month_tokens: 0,
      month_cost_usd: 0,
    },
  };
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
