import { useState } from "react";
import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import {
  ChartNoAxesCombined,
  FolderSearch,
  Grid3x3,
  List,
  X,
} from "lucide-react";
import {
  color,
  Config,
  Format,
  names,
  percent,
  ranges,
  short,
  Summary,
} from "./data";
import { Bar, Button, Card, Seg } from "./ui";
import { Calendar } from "./Calendar";

type View = { s: Summary; fmt: Format };

export function Providers({
  s,
  fmt,
  select,
}: { select?: (k: string) => void } & View) {
  const rows = [...s.headline.providers].sort(
    (a, b) => fmt.value(b) - fmt.value(a),
  );
  const total = fmt.cost ? s.headline.total_cost_usd : s.headline.total_tokens;
  if (!rows.length) return <p className="muted text-xs py-2">暂无提供方用量</p>;
  return (
    <div className="providers">
      {rows.map((p) => {
        const v = fmt.value(p),
          ratio = v / total || 0;
        return (
          <button
            key={p.id}
            disabled={!select}
            onClick={() => select?.(s.provider === p.id ? "all" : p.id)}
            className={"provider " + (s.provider === p.id ? "selected" : "")}
            title={select ? "点击筛选或取消筛选" : undefined}
          >
            <span className="flex gap-1.5 items-center min-w-0 truncate">
              <i className="dot" style={{ background: color(p.id) }} />
              <span className="truncate">{names[p.id] || p.name}</span>
            </span>
            <Bar ratio={ratio} color={color(p.id)} />
            <b>{fmt.amount(v)}</b>
            <small>{percent(ratio)}</small>
          </button>
        );
      })}
    </div>
  );
}

export function Overview({
  s,
  fmt,
  cfg,
  range,
  setRange,
  cost,
  setCost,
  provider,
  select,
  openSettings,
  scanSummary,
}: View & {
  cfg: Config;
  range: string;
  setRange: (r: string) => void;
  cost: boolean;
  setCost: (c: boolean) => void;
  provider: string;
  select: (p: string) => void;
  openSettings: () => void;
  scanSummary: string;
}) {
  const h = s.headline,
    t = s.totals,
    b = s.budget_metrics;
  const monthRatio = cfg.monthly ? b.month_cost_usd / cfg.monthly : 0;
  const date = new Date(new Date(s.generated_at).getTime() + 8 * 3600000);
  const daysInMonth = new Date(
    Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0),
  ).getUTCDate();
  const projected = (b.month_cost_usd / date.getUTCDate()) * daysInMonth;

  const unit: Record<string, string> = {
    hour: "小时",
    day: "天",
    week: "周",
    month: "月",
  };
  const labels: Record<string, string> = {
    input: "输入",
    cache_read: "缓存读取",
    cache_write: "缓存写入",
    reasoning: "推理",
    other_output: "其他输出",
  };
  const inks: Record<string, string> = {
    input: "#f46b36",
    cache_read: "#8071de",
    cache_write: "#eeb154",
    reasoning: "#458dda",
    other_output: "#40ac97",
  };
  const points = s.series.map((p) => ({
    ...p,
    amount: fmt.cost ? p.total_cost_usd : p.total_tokens,
  }));
  const total = h.total_tokens;

  return (
    <div className="stack">
      <div className="hero-grid">
        <Card className="hero-card">
          <div className="flex items-center justify-between gap-2">
            <small>今日用量</small>
            <small>{h.session_count.toLocaleString("en-US")} 会话</small>
          </div>
          <div className="flex items-baseline justify-between gap-2 mt-1">
            <strong title={b.today_tokens.toLocaleString("en-US")}>
              {short(b.today_tokens)}
            </strong>
            <b className="accent text-base">{fmt.money(b.today_cost_usd)}</b>
          </div>
          <div className="flex items-center justify-between text-xs mt-2.5">
            <span className="muted">本月 {short(b.month_tokens)}</span>
            <b>{fmt.money(b.month_cost_usd)}</b>
          </div>
          <div className="mt-1.5">
            <Bar
              ratio={monthRatio}
              color={
                cfg.monthly && b.month_cost_usd > cfg.monthly
                  ? "#e24545"
                  : "var(--accent)"
              }
            />
          </div>
          <div className="flex items-center justify-between mt-1.5">
            <small>
              {cfg.monthly
                ? `月预算 ${fmt.money(cfg.monthly)} · ${percent(monthRatio)}`
                : "未设月预算"}
            </small>
            <small>预计月底 {fmt.money(projected)}</small>
          </div>
        </Card>

        <Card className="kpi-mini-card">
          <div className="kpi-mini-grid">
            <div>
              <small>时段总计</small>
              <b title={total.toLocaleString("en-US")}>{short(total)}</b>
            </div>
            <div>
              <small>预估费用</small>
              <b className="text-[#159675]">{fmt.money(h.total_cost_usd)}</b>
            </div>
            <div>
              <small>缓存读取</small>
              <b className="text-[#8570ed]">{percent(t.cached_input / total)}</b>
            </div>
            <div>
              <small>缓存节省</small>
              <b>{fmt.money(t.cache_saved_usd)}</b>
            </div>
          </div>
        </Card>
      </div>

      {!total && (
        <div className="empty-box">
          <FolderSearch size={16} className="shrink-0 accent" />
          <div className="min-w-0 flex-1">
            <div className="text-xs font-medium">当前范围暂无用量</div>
            <small className="block truncate">
              {scanSummary || "可在设置中查看扫描目录或添加自定义 Codex 路径"}
            </small>
          </div>
          <Button className="flat" onClick={openSettings}>
            检查目录
          </Button>
        </div>
      )}

      <div className="tools">
        <Seg label="时段" opts={ranges} value={range} onChange={setRange} />
        <Seg
          label="指标"
          value={cost ? "cost" : "token"}
          opts={{ token: "Token", cost: "费用" }}
          onChange={(v) => setCost(v === "cost")}
        />
      </div>

      {provider !== "all" && (
        <div className="flex items-center">
          <Button className="flat" onClick={() => select("all")}>
            已筛选：{names[provider] || provider}
            <X size={12} />
          </Button>
        </div>
      )}

      <Card
        title={
          <>
            <ChartNoAxesCombined size={15} />
            {fmt.cost ? "费用" : "Token"} 趋势
          </>
        }
        tools={
          <small>
            按{unit[s.series_granularity]} · {fmt.cost ? fmt.symbol : "Token"}
          </small>
        }
      >
        <div className="chart">
          <ResponsiveContainer width="100%" height="100%">
            <AreaChart
              data={points}
              margin={{ top: 6, right: 8, left: -12, bottom: 0 }}
            >
              <defs>
                <linearGradient id="fade" x1="0" x2="0" y1="0" y2="1">
                  <stop offset="0%" stopColor="#fa723d" stopOpacity=".24" />
                  <stop offset="100%" stopColor="#fa723d" stopOpacity=".01" />
                </linearGradient>
              </defs>
              <CartesianGrid
                vertical={false}
                stroke="var(--line)"
                strokeDasharray="3 3"
              />
              <XAxis
                dataKey="label"
                axisLine={false}
                tickLine={false}
                tickMargin={6}
                minTickGap={22}
                interval="preserveStartEnd"
                tick={{ fill: "var(--muted)", fontSize: 10 }}
              />
              <YAxis
                width={54}
                axisLine={false}
                tickLine={false}
                tickMargin={6}
                tickFormatter={fmt.amount}
                tick={{ fill: "var(--muted)", fontSize: 10 }}
              />
              <Tooltip
                cursor={{ stroke: "var(--muted)", strokeDasharray: "3" }}
                content={({ active, payload }) => {
                  const p = payload?.[0]?.payload;
                  return active && p ? (
                    <div className="charttip">
                      <small>{p.label}</small>
                      <b>{p.total_tokens.toLocaleString("en-US")} Token</b>
                      <span>{fmt.money(p.total_cost_usd)}</span>
                    </div>
                  ) : null;
                }}
              />
              <Area
                type="monotone"
                dataKey="amount"
                isAnimationActive={false}
                stroke="var(--accent)"
                strokeWidth={2.2}
                fill="url(#fade)"
                dot={
                  points.length <= 7
                    ? { r: 3, fill: "var(--paper)", strokeWidth: 2 }
                    : false
                }
                activeDot={{ r: 4.5, fill: "var(--accent)" }}
              />
            </AreaChart>
          </ResponsiveContainer>
          {!total && (
            <div className="absolute inset-0 grid place-items-center muted text-xs pointer-events-none">
              暂无趋势数据
            </div>
          )}
        </div>
      </Card>

      <div className="split-grid">
        <Card
          title="提供方占比"
          tools={
            s.provider !== "all" ? (
              <Button className="flat" onClick={() => select("all")}>
                清除
                <X size={12} />
              </Button>
            ) : (
              <small>点按筛选</small>
            )
          }
        >
          <Providers s={s} fmt={fmt} select={select} />
        </Card>
        <Card title="Token 构成" tools={<small>{short(total)}</small>}>
          <div className="flex h-2.5 rounded-full overflow-hidden mb-3 gap-0.5 bg-[var(--track)]">
            {Object.keys(labels).map((k) => (
              <i
                key={k}
                style={{
                  width: percent(s.breakdown[k] / total),
                  background: inks[k],
                }}
              />
            ))}
          </div>
          <div className="grid grid-cols-2 gap-x-4 gap-y-1.5">
            {Object.entries(labels).map(([k, label]) => (
              <div key={k} className="flex items-center gap-1.5 text-xs">
                <i className="dot" style={{ background: inks[k] }} />
                <span>{label}</span>
                <small className="ml-auto">{short(s.breakdown[k])}</small>
              </div>
            ))}
          </div>
        </Card>
      </div>
    </div>
  );
}

export function Details({
  s,
  fmt,
  range,
  setRange,
  cost,
  setCost,
}: View & {
  range: string;
  setRange: (r: string) => void;
  cost: boolean;
  setCost: (c: boolean) => void;
}) {
  const [mode, setMode] = useState("list");
  const rows = [...s.by_model].sort((a, b) => fmt.value(b) - fmt.value(a));
  const total = fmt.cost ? s.headline.total_cost_usd : s.headline.total_tokens;

  return (
    <div className="stack">
      <div className="tools">
        <Seg label="时段" opts={ranges} value={range} onChange={setRange} />
        <Seg
          label="指标"
          value={cost ? "cost" : "token"}
          opts={{ token: "Token", cost: "费用" }}
          onChange={(v) => setCost(v === "cost")}
        />
      </div>

      <Card title="模型排行" tools={<small>{rows.length} 个模型</small>}>
        {rows.length ? (
          <div className="overflow-x-auto">
            <table>
              <thead>
                <tr>
                  <th>模型</th>
                  <th>Token</th>
                  <th>费用</th>
                  <th>占比</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={r.model + r.provider}>
                    <td className="max-w-[140px]">
                      <div className="flex items-center gap-1.5 truncate">
                        <i
                          className="dot shrink-0"
                          style={{ background: color(r.provider) }}
                          title={names[r.provider] || r.provider}
                        />
                        <span className="truncate" title={r.model}>
                          {r.model}
                        </span>
                      </div>
                    </td>
                    <td>{short(r.tokens)}</td>
                    <td>{fmt.money(r.cost_usd)}</td>
                    <td>{percent(fmt.value(r) / total)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="muted text-xs py-2">暂无模型数据</p>
        )}
      </Card>

      <Card
        title="每日用量"
        tools={
          <Seg
            opts={{
              list: <List size={14} aria-label="列表" />,
              grid: <Grid3x3 size={14} aria-label="热力图" />,
            }}
            value={mode}
            onChange={setMode}
            label="每日视图"
          />
        }
      >
        {mode === "grid" ? (
          <Calendar days={s.heatmap_days} provider={s.provider} fmt={fmt} />
        ) : s.by_day.length ? (
          <div className="overflow-x-auto">
            <table className="days">
              <thead>
                <tr>
                  <th>日期</th>
                  <th>请求</th>
                  <th>Token</th>
                  <th>费用</th>
                </tr>
              </thead>
              <tbody>
                {s.by_day.map((d) => (
                  <tr key={d.day}>
                    <td>{d.day}</td>
                    <td>{d.requests.toLocaleString("en-US")}</td>
                    <td>{short(d.tokens)}</td>
                    <td>{fmt.money(d.cost_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="muted text-xs py-2">暂无每日用量</p>
        )}
      </Card>
    </div>
  );
}
