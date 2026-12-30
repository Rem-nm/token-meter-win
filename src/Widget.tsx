import { ExternalLink, GripHorizontal, RefreshCw, X } from "lucide-react";
import { Config, Format, percent, short, Summary } from "./data";
import { Bar, Logo, Seg } from "./ui";
import { Calendar } from "./Calendar";
import { Providers } from "./Usage";

export function Widget({
  s,
  fmt,
  cfg,
  env,
  choose,
  action,
  refresh,
  busy,
  notice,
}: {
  s: Summary;
  fmt: Format;
  cfg: Config;
  env: string;
  choose: (env: string) => void;
  action: (n: string) => void;
  refresh: () => void;
  busy: boolean;
  notice: string;
}) {
  const b = s.budget_metrics,
    r = cfg.monthly ? b.month_cost_usd / cfg.monthly : 0;
  return (
    <div className="widget" style={{ opacity: cfg.opacity }}>
      <header data-tauri-drag-region>
        <Logo />
        <b>TokenMeter</b>
        <GripHorizontal size={17} className="muted mx-auto" />
        <button title="刷新" disabled={busy} onClick={refresh}>
          <RefreshCw size={14} className={busy ? "animate-spin" : ""} />
        </button>
        <button title="打开主看板" onClick={() => action("open")}>
          <ExternalLink size={15} />
        </button>
        <button title="隐藏" onClick={() => action("hide")}>
          <X size={16} />
        </button>
      </header>
      <div className="flex justify-between items-center">
        <small title={notice}>今日用量 {notice && "· " + notice}</small>
        <Seg
          opts={{ [cfg.env]: "本机", all: "全部" }}
          value={env}
          onChange={choose}
          label="设备"
        />
      </div>
      <div className="flex items-baseline justify-between">
        <strong>{short(b.today_tokens)}</strong>
        <b className="accent">{fmt.money(b.today_cost_usd)}</b>
      </div>
      <div className="flex justify-between">
        <small>本月 {short(b.month_tokens)} Token</small>
        <b>{fmt.money(b.month_cost_usd)}</b>
      </div>
      <Bar ratio={r} />
      <small>
        {cfg.monthly
          ? "预算 " + fmt.money(cfg.monthly) + " · " + percent(r)
          : "未设置月预算"}
      </small>
      <div className="widget-lower">
        <div>
          <small>近 7 周</small>
          <Calendar days={s.heatmap_days} provider="all" fmt={fmt} mini />
        </div>
        <div className="min-w-0 flex-1">
          <small>近 90 天 · Top 3</small>
          <Providers s={s} fmt={fmt} mini />
        </div>
      </div>
    </div>
  );
}
