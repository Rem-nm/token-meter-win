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
  Boxes,
  ChartNoAxesCombined,
  Coins,
  DatabaseZap,
  Grid3x3,
  List,
  X,
} from "lucide-react";
import { color, Format, names, percent, short, Summary } from "./data";
import { Bar, Button, Card, Seg } from "./ui";
import { Calendar } from "./Calendar";

type View = { s: Summary; fmt: Format };
export function Providers({
  s,
  fmt,
  select,
  mini = false,
}: { select?: (k: string) => void; mini?: boolean } & View) {
  const rows = [...s.headline.providers].sort(
    (a, b) => fmt.value(b) - fmt.value(a),
  );
  const total = fmt.cost ? s.headline.total_cost_usd : s.headline.total_tokens;
  if (!rows.length) return <p className="muted py-3">暂无提供方用量</p>;
  return (
    <div className={"providers " + (mini ? "compact" : "")}>
      {rows.slice(0, mini ? 3 : undefined).map((p) => {
        const v = fmt.value(p),
          ratio = v / total || 0;
        return (
          <button
            key={p.id}
            disabled={!select}
            onClick={() => select?.(s.provider === p.id ? "all" : p.id)}
            className="provider"
            title={select ? "点击筛选或取消筛选" : undefined}
          >
            <span className="flex gap-2 items-center">
              <i className="dot" style={{ background: color(p.id) }} />
              {names[p.id] || p.name}
            </span>
            <Bar ratio={ratio} color={color(p.id)} />
            {!mini && <b>{fmt.amount(v)}</b>}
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
  select,
}: View & { select: (p: string) => void }) {
  const h = s.headline,
    t = s.totals;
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
    <>
      <div className="grid grid-cols-3 gap-4">
        {[
          {
            title: "总处理 Token",
            icon: Boxes,
            n: total.toLocaleString("en-US"),
            desc: h.session_count.toLocaleString("en-US") + " 个会话",
            ink: "var(--accent)",
          },
          {
            title: "预估费用",
            icon: Coins,
            n: fmt.money(h.total_cost_usd),
            desc: "缓存节省 " + fmt.money(t.cache_saved_usd),
            ink: "#159675",
          },
          {
            title: "缓存读取",
            icon: DatabaseZap,
            n: t.cached_input.toLocaleString("en-US"),
            desc: "占总用量 " + percent(t.cached_input / total),
            ink: "#8570ed",
          },
        ].map(({ title, icon: Icon, n, desc, ink }) => (
          <Card key={title} className="kpi">
            <div className="flex items-center gap-2 muted">
              <span
                style={{
                  color: ink,
                  background: "color-mix(in srgb," + ink + " 11%, transparent)",
                }}
              >
                <Icon size={16} />
              </span>
              {title}
            </div>
            <strong title={n}>{n}</strong>
            <small>{desc}</small>
          </Card>
        ))}
      </div>
      <Card
        title={
          <>
            <ChartNoAxesCombined size={18} />
            {fmt.cost ? "费用" : "Token"} 趋势
          </>
        }
        tools={
          <small>
            按{unit[s.series_granularity]}统计 ·{" "}
            {fmt.cost ? fmt.symbol : "Token"}
          </small>
        }
      >
        <div className="chart">
          <ResponsiveContainer width="100%" height="100%">
            <AreaChart
              data={points}
              margin={{ top: 8, right: 18, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id="fade" x1="0" x2="0" y1="0" y2="1">
                  <stop offset="0%" stopColor="#fa723d" stopOpacity=".23" />
                  <stop offset="100%" stopColor="#fa723d" stopOpacity=".01" />
                </linearGradient>
              </defs>
              <CartesianGrid
                vertical={false}
                stroke="var(--line)"
                strokeDasharray="4 4"
              />
              <XAxis
                dataKey="label"
                axisLine={false}
                tickLine={false}
                tickMargin={10}
                minTickGap={23}
                interval="preserveStartEnd"
                tick={{ fill: "var(--muted)", fontSize: 11 }}
              />
              <YAxis
                width={67}
                axisLine={false}
                tickLine={false}
                tickMargin={12}
                tickFormatter={fmt.amount}
                tick={{ fill: "var(--muted)", fontSize: 11 }}
              />
              <Tooltip
                cursor={{ stroke: "var(--muted)", strokeDasharray: "4" }}
                content={({ active, payload }) => {
                  const p = payload?.[0]?.payload;
                  return active && p ? (
                    <div className="charttip">
                      <small>{p.label}</small>
                      <b>{p.total_tokens.toLocaleString("en-US")} Token</b>
                      {fmt.money(p.total_cost_usd)}
                    </div>
                  ) : null;
                }}
              />
              <Area
                type="monotone"
                dataKey="amount"
                isAnimationActive={false}
                stroke="var(--accent)"
                strokeWidth={2.6}
                fill="url(#fade)"
                dot={
                  points.length <= 7
                    ? { r: 3.6, fill: "var(--paper)", strokeWidth: 2 }
                    : false
                }
                activeDot={{ r: 5, fill: "var(--accent)" }}
              />
            </AreaChart>
          </ResponsiveContainer>
          {!total && (
            <div className="absolute inset-0 grid place-items-center muted text-sm pointer-events-none">
              所选时段暂无用量
            </div>
          )}
        </div>
      </Card>
      <div className="grid grid-cols-[1.3fr_1fr] gap-4">
        <Card
          title="提供方占比"
          tools={
            s.provider !== "all" ? (
              <Button className="flat" onClick={() => select("all")}>
                清除筛选
                <X size={13} />
              </Button>
            ) : (
              <small>点击筛选</small>
            )
          }
        >
          <Providers s={s} fmt={fmt} select={select} />
        </Card>
        <Card title="Token 构成" tools={<small>{short(total)} Token</small>}>
          <div className="flex h-3 rounded-full overflow-hidden mb-4 gap-0.5 bg-[var(--track)]">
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
          <div className="grid grid-cols-2 gap-x-5 gap-y-3">
            {Object.entries(labels).map(([k, label]) => (
              <div key={k} className="flex items-center gap-2 text-xs">
                <i className="dot" style={{ background: inks[k] }} />
                {label}
                <small className="ml-auto">{short(s.breakdown[k])}</small>
              </div>
            ))}
          </div>
        </Card>
      </div>
    </>
  );
}

export function Details({ s, fmt }: View) {
  const [mode, setMode] = useState("list");
  const rows = [...s.by_model].sort((a, b) => fmt.value(b) - fmt.value(a));
  const total = fmt.cost ? s.headline.total_cost_usd : s.headline.total_tokens;
  return (
    <>
      <Card title="模型排行" tools={<small>{rows.length} 个模型</small>}>
        <table>
          <thead>
            <tr>
              <th>模型</th>
              <th>提供方</th>
              <th>Token</th>
              <th>费用</th>
              <th>占比</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={r.model + r.provider}>
                <td>
                  <small className="mr-3">{i + 1}</small>
                  {r.model}
                </td>
                <td>
                  <i
                    className="dot mr-2"
                    style={{ background: color(r.provider) }}
                  />
                  {names[r.provider] || r.provider}
                </td>
                <td>{r.tokens.toLocaleString("en-US")}</td>
                <td>{fmt.money(r.cost_usd)}</td>
                <td>{percent(fmt.value(r) / total)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!rows.length && <p className="muted pt-4">暂无模型数据</p>}
      </Card>
      <Card
        title="每日用量"
        tools={
          <Seg
            opts={{
              list: <List size={16} aria-label="列表" />,
              grid: <Grid3x3 size={16} aria-label="热力图" />,
            }}
            value={mode}
            onChange={setMode}
            label="每日视图"
          />
        }
      >
        {mode === "grid" ? (
          <Calendar days={s.heatmap_days} provider={s.provider} fmt={fmt} />
        ) : (
          <>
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
                    <td>{d.tokens.toLocaleString("en-US")}</td>
                    <td>{fmt.money(d.cost_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {!s.by_day.length && <p className="muted pt-4">暂无每日用量</p>}
          </>
        )}
      </Card>
    </>
  );
}
