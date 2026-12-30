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
  Bot,
  ChevronDown,
  ChevronUp,
  Clock3,
  CodeXml,
  Command,
  Leaf,
  Orbit,
  Sparkles,
  Terminal,
  TrendingUp,
  Wand2,
} from "lucide-react";
import {
  allChartIds,
  chartIds,
  color,
  Config,
  Format,
  names,
  percent,
  projectionFactor,
  short,
  Summary,
} from "./data";
import { Bar, Button, Card, Seg } from "./ui";
import { Calendar } from "./Calendar";

type Props = { s: Summary; fmt: Format };
const label = (s: Summary, id: string) =>
  s.headline.providers.find((p) => p.id === id)?.name || names[id] || id;
function Dot({ id }: { id: string }) {
  return <i className="dot shrink-0" style={{ background: color(id) }} />;
}

function ProviderHeroCard({
  s,
  fmt,
  select,
}: { select: (id: string) => void } & Props) {
  const [expanded, expand] = useState(false);
  const h = s.headline;
  const ranked = [...h.providers].sort((a, b) => b.tokens - a.tokens);
  return (
    <Card className="hero-card">
      <div className="muted">{fmt.cost ? "总费用" : "处理的 token"}</div>
      <strong title={h.total_tokens.toLocaleString("en-US") + " Token"}>
        {fmt.cost ? fmt.money(h.total_cost_usd) : short(h.total_tokens)}
      </strong>
      <div className="hero-meta">
        <span>{h.session_count} 个会话</span>
        <Clock3 size={12} />
        {new Date(s.generated_at).toLocaleTimeString("zh-CN", {
          hour: "2-digit",
          minute: "2-digit",
        })}{" "}
        更新
      </div>
      {!ranked.length && <div className="no-data">此范围内暂无会话</div>}
      {ranked.slice(0, expanded ? undefined : 6).map((p) => {
        const Icon =
          (
            {
              codex: Terminal,
              claude_code: Sparkles,
              antigravity: Orbit,
              dsh: Bot,
              cursor: Command,
              gemini: Wand2,
            } as Record<string, typeof Bot>
          )[p.id] || CodeXml;
        const selected = s.provider === p.id;
        return (
          <button
            key={p.id}
            className="provider"
            aria-pressed={selected}
            title={selected ? "取消筛选" : p.name}
            onClick={() => select(selected ? "all" : p.id)}
          >
            <Dot id={p.id} />
            <span className="provider-icon" style={{ color: color(p.id) }}>
              <Icon size={16} />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate">
                <b>{p.name}</b> <small>{p.sessions} 个会话</small>
              </span>
              <small className="block truncate">
                占 token 的 {percent(p.tokens / h.total_tokens)} ·{" "}
                {fmt.money(p.cost_usd)}
              </small>
            </span>
            <b>{fmt.amount(fmt.value(p))}</b>
          </button>
        );
      })}
      {ranked.length > 6 && (
        <button className="expand-list" onClick={() => expand(!expanded)}>
          {expanded ? (
            <>
              收起 <ChevronUp size={14} />
            </>
          ) : (
            <>
              展开全部 ({ranked.length} 个平台) <ChevronDown size={14} />
            </>
          )}
        </button>
      )}
    </Card>
  );
}

function UsageChartCard({ s, fmt }: Props) {
  const allIds = allChartIds(s);
  const ids = chartIds(s);
  const interval =
    ({ hour: "每小时", week: "每周", month: "每月" } as Record<string, string>)[
      s.series_granularity
    ] || "每天";
  const points = s.series.map((p) => ({
    label: p.label,
    values: ids.map(
      (id) =>
        (fmt.cost ? p.by_provider_cost_usd : p.by_provider_tokens)?.[id] ??
        (ids.length === 1 ? (fmt.cost ? p.total_cost_usd : p.total_tokens) : 0),
    ),
  }));
  return (
    <Card
      title={interval + (fmt.cost ? "产生的费用" : "处理的 token")}
      tools={allIds.length > ids.length && <small>按 token 排名前 6</small>}
    >
      {points.length && ids.length ? (
        <>
          <div className="chart">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart
                data={points}
                margin={{ top: 8, right: 10, left: 0, bottom: 0 }}
              >
                <defs>
                  {ids.map((id, i) => (
                    <linearGradient
                      key={id}
                      id={"area" + i}
                      x1="0"
                      x2="0"
                      y1="0"
                      y2="1"
                    >
                      <stop stopColor={color(id)} stopOpacity=".22" />
                      <stop
                        offset="1"
                        stopColor={color(id)}
                        stopOpacity=".015"
                      />
                    </linearGradient>
                  ))}
                </defs>
                <CartesianGrid vertical={false} stroke="var(--hairline)" />
                <XAxis
                  dataKey="label"
                  axisLine={false}
                  tickLine={false}
                  tick={{ fontSize: 10, fill: "var(--muted)" }}
                  minTickGap={30}
                  interval="preserveStartEnd"
                />
                <YAxis
                  width={48}
                  axisLine={false}
                  tickLine={false}
                  tickCount={4}
                  tick={{ fontSize: 10, fill: "var(--muted)" }}
                  tickFormatter={(v) =>
                    fmt.cost ? fmt.symbol + short(v * fmt.factor) : short(v)
                  }
                />
                <Tooltip
                  cursor={{ stroke: "var(--muted)", strokeDasharray: "3 3" }}
                  content={({ active, payload }) => {
                    const point = payload?.[0]?.payload as
                      (typeof points)[number] | undefined;
                    return active && point ? (
                      <div className="charttip">
                        <b>{point.label}</b>
                        {ids.map((id, i) => (
                          <span key={id} className="flex items-center gap-2">
                            <Dot id={id} />
                            {label(s, id)}
                            <b className="ml-auto">
                              {fmt.amount(point.values[i])}
                            </b>
                          </span>
                        ))}
                      </div>
                    ) : null;
                  }}
                />
                {ids.map((id, i) => (
                  <Area
                    key={id}
                    name={label(s, id)}
                    type="monotone"
                    dataKey={"values[" + i + "]"}
                    stroke={color(id)}
                    strokeWidth={1.8}
                    fill={"url(#area" + i + ")"}
                    dot={points.length === 1}
                    isAnimationActive={false}
                  />
                ))}
              </AreaChart>
            </ResponsiveContainer>
          </div>
          <div className="legend">
            {ids.map((id) => (
              <span key={id}>
                <Dot id={id} />
                {label(s, id)}
              </span>
            ))}
          </div>
        </>
      ) : (
        <div className="no-data">此范围内暂无趋势数据</div>
      )}
    </Card>
  );
}

function KpiGridCard({ s, fmt }: Props) {
  const t = s.totals;
  return (
    <Card>
      <div className="kpis">
        {[
          t.processed_tokens,
          t.cached_input,
          t.uncached_input,
          t.output_tokens,
        ].map((n, i) => (
          <div key={i}>
            <small>
              {["处理的 token", "缓存的输入", "未缓存的输入", "输出"][i]}
            </small>
            <b title={n.toLocaleString()}>{short(n)}</b>
          </div>
        ))}
      </div>
      <div className="savings">
        <Leaf size={16} />
        缓存节省<b className="ml-auto">{fmt.money(t.cache_saved_usd)}</b>
      </div>
    </Card>
  );
}
function TypeBreakdownCard({ s }: Pick<Props, "s">) {
  const items = [
    "input",
    "cache_read",
    "cache_write",
    "reasoning",
    "other_output",
  ].map((k, i) => ({
    name: ["输入", "缓存读取", "缓存写入", "推理", "其他输出"][i],
    value: s.breakdown[k] || 0,
    background: [
      "var(--ink)",
      "var(--violet)",
      "var(--azure)",
      "var(--coral)",
      "#14b8a6",
    ][i],
  }));
  return (
    <Card title="按类型统计的 token">
      <div className="stack-bar">
        {items.map((v) => (
          <i
            key={v.name}
            style={{ flexGrow: v.value, background: v.background }}
          />
        ))}
      </div>
      <div className="breakdown">
        {items.map((v) => (
          <div key={v.name}>
            <i style={{ background: v.background }} />
            {v.name}
            <b className="ml-auto" title={v.value.toLocaleString()}>
              {short(v.value)}
            </b>
          </div>
        ))}
      </div>
    </Card>
  );
}

function DetailTableCard({ s, fmt }: Props) {
  const [mode, setMode] = useState("model");
  const model = mode === "model";
  const total = fmt.cost ? s.headline.total_cost_usd : s.headline.total_tokens;
  const rows = model
    ? [...s.by_model].sort((a, b) => fmt.value(b) - fmt.value(a))
    : s.by_day;
  return (
    <Card
      className="details"
      title="明细"
      tools={
        <Seg
          opts={{ model: "模型", day: "每日", heat: "热力图" }}
          value={mode}
          onChange={setMode}
          label="明细"
        />
      }
    >
      {mode === "heat" ? (
        <Calendar days={s.heatmap_days} provider={s.provider} fmt={fmt} />
      ) : rows.length ? (
        <div className="overflow-x-auto">
          <table>
            <thead>
              <tr>
                <th>{model ? "模型" : "日期"}</th>
                <th>Token</th>
                <th>费用</th>
                <th>{model ? "占比" : "请求"}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={"day" in r ? r.day : r.provider + "/" + r.model}>
                  <td>
                    {"day" in r ? (
                      r.day
                    ) : (
                      <div
                        className="flex items-center gap-1.5 max-w-[170px]"
                        title={label(s, r.provider) + " · " + r.model}
                      >
                        <Dot id={r.provider} />
                        <span className="truncate">{r.model}</span>
                      </div>
                    )}
                  </td>
                  <td>{short(r.tokens)}</td>
                  <td>{fmt.money(r.cost_usd)}</td>
                  <td>
                    {model
                      ? percent(total ? fmt.value(r) / total : 0)
                      : r.requests.toLocaleString()}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="no-data">暂无明细</div>
      )}
    </Card>
  );
}

export function Dashboard({
  s,
  fmt,
  select,
}: Props & { select: (id: string) => void }) {
  return (
    <div className="dashboard">
      <ProviderHeroCard {...{ s, fmt, select }} />
      <div className="trend-metrics">
        <UsageChartCard {...{ s, fmt }} />
        <KpiGridCard {...{ s, fmt }} />
      </div>
      <TypeBreakdownCard s={s} />
      <DetailTableCard {...{ s, fmt }} />
    </div>
  );
}

export function BudgetLimitCard({
  s,
  fmt,
  cfg,
  edit,
}: Props & { cfg: Config; edit: () => void }) {
  const b = s.budget_metrics;
  const factor = projectionFactor(s.generated_at);
  return (
    <Card
      title="用量限制"
      tools={
        <Button className="flat" onClick={edit}>
          编辑预算
        </Button>
      }
    >
      <div className="split-grid">
        {["今日", "本月"].map((title, i) => (
          <div key={title} className="budget">
            <b>{title}</b>
            {[
              [
                i ? b.month_cost_usd : b.today_cost_usd,
                i ? cfg.monthly : cfg.daily,
              ],
              [
                i ? b.month_tokens : b.today_tokens,
                i ? cfg.monthly_tokens : cfg.daily_tokens,
              ],
            ].map(([used, limit], j) => {
              const show = j ? short : fmt.money;
              const ratio = limit ? used / limit : 0;
              return (
                <div key={j} className="space-y-1.5">
                  <div className="flex justify-between">
                    <span>{j ? "Token" : "费用"}</span>
                    <b>
                      {show(used)}{" "}
                      <small>{limit ? "/ " + show(limit) : "未设置上限"}</small>
                    </b>
                  </div>
                  <Bar
                    ratio={ratio}
                    color={
                      ratio > 1
                        ? "var(--coral)"
                        : j
                          ? "var(--azure)"
                          : "var(--violet)"
                    }
                  />
                  {limit > 0 && (
                    <small>
                      {percent(ratio)} · {ratio > 1 ? "已超出 " : "剩余 "}
                      {show(Math.abs(limit - used))}
                    </small>
                  )}
                </div>
              );
            })}
          </div>
        ))}
      </div>
      <div className="projection">
        <span className="flex items-center gap-2">
          <TrendingUp size={16} />
          预计月底用量
        </span>
        <b>
          {fmt.money(factor * b.month_cost_usd)} ·{" "}
          {short(factor * b.month_tokens)} Token
        </b>
        <small>根据本月截至数据更新日的日均用量估算。</small>
      </div>
    </Card>
  );
}
