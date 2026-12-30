import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ChevronDown,
  CloudOff,
  Layers3,
  LayoutDashboard,
  Maximize2,
  Minimize2,
  Pin,
  RefreshCw,
  Settings2,
  X,
} from "lucide-react";
import {
  Config,
  defaults,
  emptySummary,
  format,
  Info,
  names,
  percent,
  short,
  Summary,
} from "./data";
import { Bar, Logo, ResizeHandles, Seg } from "./ui";
import { Details, Overview } from "./Usage";
import { Settings } from "./Settings";
import "./style.css";

const native = isTauri();

const initial: Info = {
  config: defaults,
  autostart: false,
  status: {
    busy: false,
    last_scan: "",
    last_sync: "",
    rate_source: "",
    rate_updated: "",
    scan_summary: "",
    scan_roots: [],
    error: "",
    logs: [],
  },
};

const tabs = [
  { label: "总览", icon: LayoutDashboard },
  { label: "明细", icon: Layers3 },
  { label: "设置", icon: Settings2 },
];

const getReport = (
  range: string,
  env: string,
  provider: string,
  refresh = false,
) => invoke<Summary>("report", { range, env, provider, refresh });

function App() {
  const [info, setInfo] = useState<Info>(initial);
  const cfg = info.config,
    status = info.status;
  const [ready, setReady] = useState(!native);
  const [page, setPage] = useState(0);
  const [range, setRange] = useState("7d");
  const [cost, setCost] = useState(false);
  const [selection, choose] = useState("");
  const env = selection || cfg.env;
  const [provider, select] = useState("all");
  const [envs, setEnvs] = useState<string[]>([]);
  const [s, setSummary] = useState<Summary>(() =>
    emptySummary(defaults.env, defaults.rate),
  );
  const [rev, update] = useState(0);
  const [error, warn] = useState("");
  const [fallback, setFallback] = useState("");
  const [loading, setLoading] = useState(false);
  const [winHeight, setWinHeight] = useState(() => window.innerHeight);
  const force = useRef(false);
  const bodyRef = useRef<HTMLDivElement>(null);

  const busy = loading || status.busy;
  const reload = () => update((v) => v + 1);

  const scan = (full: boolean) => {
    if (native) invoke("scan", { full }).catch((e) => warn(String(e)));
  };

  const refresh = () => {
    if (!native) return;
    force.current = env !== cfg.env;
    if (force.current) reload();
    scan(false);
  };

  async function save(config: Config, token = "") {
    if (native) await invoke("configure", { config, token });
    setInfo((old) => ({ ...old, config }));
    if (cfg.env !== config.env || cfg.server !== config.server) {
      choose("");
      select("all");
      setEnvs([]);
    }
    if (cfg.rate !== config.rate) reload();
  }

  const action = (name: string) => {
    if (!native) return;
    invoke("action", { name }).catch((e) => warn(String(e)));
  };

  useEffect(() => {
    const onResize = () => setWinHeight(window.innerHeight);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    if (!native) return;
    async function fetchInfo(shouldReload: boolean) {
      try {
        setInfo(await invoke<Info>("info"));
        setReady(true);
        if (shouldReload) reload();
      } catch (e) {
        warn(String(e));
      }
    }
    const off = listen<boolean>("changed", (e) => fetchInfo(e.payload));
    fetchInfo(false);
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const apply = () =>
      document.documentElement.classList.toggle(
        "dark",
        cfg.theme === "dark" || (cfg.theme === "system" && media.matches),
      );
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [cfg.theme]);

  useEffect(() => {
    if (!native || !cfg.server || env !== cfg.env) return;
    let current = true;
    getReport("24h", "all", "all")
      .then((d) => {
        if (current) setEnvs(d.filters.envs);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [cfg.server, cfg.env, env, status.last_sync]);

  const filter = page === 2 ? "all" : provider;
  useEffect(() => {
    if (!ready) return;
    if (!native) {
      setSummary(emptySummary(env, cfg.rate));
      return;
    }
    let active = true;
    const isForce = force.current;
    force.current = false;
    async function load() {
      setLoading(true);
      try {
        let d: Summary,
          reason = "";
        try {
          if (env !== cfg.env && !cfg.server) throw Error("请先在设置中配置服务器");
          d = await getReport(range, env, filter, isForce);
          if (env !== cfg.env) setEnvs(d.filters.envs);
        } catch (e) {
          if (env === cfg.env) throw e;
          reason = String(e);
          d = await getReport(range, cfg.env, filter);
        }
        if (active) {
          setSummary(d);
          setFallback(reason);
        }
      } catch (e) {
        if (active) warn(String(e));
      } finally {
        if (active) setLoading(false);
      }
    }
    load();
    return () => {
      active = false;
    };
  }, [range, env, cfg.env, cfg.server, cfg.rate, filter, rev, ready]);

  const activeRate = cfg.auto_rate
    ? cfg.rate
    : s.env === cfg.env
      ? cfg.rate
      : s.usd_cny_rate;
  const fmt = format(cfg, activeRate, cost);

  const toggleCurrency = () =>
    save({ ...cfg, currency: cfg.currency === "USD" ? "CNY" : "USD" }).catch(
      (e) => warn(String(e)),
    );

  const options = [...new Set([cfg.env, "all", ...(cfg.server ? envs : [])])];
  const optionLabel = (id: string) =>
    id === cfg.env ? "本机 · " + cfg.env : id === "all" ? "全部设备" : id;

  const isMini = winHeight < 220;
  const b = s.budget_metrics;
  const monthRatio = cfg.monthly ? b.month_cost_usd / cfg.monthly : 0;
  const notice =
    error || (fallback ? "已回退至本机 · " + fallback : status.error);
  const miniTag = fallback ? "仅本机" : status.error ? "异常" : "";

  if (isMini) {
    return (
      <div className="widget-app mini-mode" style={{ opacity: cfg.opacity }}>
        <ResizeHandles />
        <header className="w-head" data-tauri-drag-region>
          <Logo />
          <Seg
            opts={{ [cfg.env]: "本机", all: "全部" }}
            value={env}
            onChange={(v) => {
              choose(v);
              select("all");
            }}
            label="设备"
          />
          {miniTag && (
            <span
              className="mini-tag"
              title={notice}
              onClick={() => {
                setPage(2);
                action("expand");
              }}
            >
              {miniTag}
            </span>
          )}
          <div className="ml-auto flex items-center gap-0.5">
            <button
              className={"icon-btn " + (cfg.top ? "active" : "")}
              title={cfg.top ? "取消置顶" : "置顶浮窗"}
              onClick={() => action("pin")}
            >
              <Pin size={13} />
            </button>
            <button
              className="icon-btn"
              title="展开完整小组件"
              onClick={() => action("expand")}
            >
              <Maximize2 size={13} />
            </button>
            <button
              className="icon-btn"
              title="刷新"
              disabled={busy}
              onClick={refresh}
            >
              <RefreshCw size={13} className={busy ? "animate-spin" : ""} />
            </button>
            <button
              className="icon-btn"
              title="隐藏至托盘"
              onClick={() => action("hide")}
            >
              <X size={14} />
            </button>
          </div>
        </header>
        <div className="mini-body">
          <div className="flex items-baseline justify-between gap-2">
            <strong title={b.today_tokens.toLocaleString("en-US")}>
              {short(b.today_tokens)}
            </strong>
            <button
              className="accent-btn"
              title="点击切换 USD / CNY"
              onClick={toggleCurrency}
            >
              {fmt.money(b.today_cost_usd)}
            </button>
          </div>
          <div className="flex items-center justify-between text-[11px] muted mt-1">
            <span>本月 {short(b.month_tokens)}</span>
            <span>
              {fmt.money(b.month_cost_usd)}
              {cfg.monthly ? ` / ${percent(monthRatio)}` : ""}
            </span>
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
        </div>
      </div>
    );
  }

  return (
    <div className="widget-app" style={{ opacity: cfg.opacity }}>
      <ResizeHandles />
      <header className="w-head" data-tauri-drag-region>
        <Logo />
        <label className="device-pick">
          <span className="truncate">{optionLabel(env)}</span>
          <ChevronDown size={13} className="shrink-0 muted" />
          <select
            aria-label="设备"
            value={env}
            onChange={(e) => {
              choose(e.target.value);
              select("all");
            }}
          >
            {options.map((id) => (
              <option key={id} value={id}>
                {optionLabel(id)}
              </option>
            ))}
          </select>
        </label>
        <div className="ml-auto flex items-center gap-0.5">
          <button
            className="icon-btn currency-btn"
            title="切换 USD / CNY"
            onClick={toggleCurrency}
          >
            {cfg.currency}
          </button>
          <button
            className={"icon-btn " + (cfg.top ? "active" : "")}
            title={cfg.top ? "取消置顶" : "置顶浮窗"}
            onClick={() => action("pin")}
          >
            <Pin size={13} />
          </button>
          <button
            className="icon-btn"
            title="折叠为极简条"
            onClick={() => action("compact")}
          >
            <Minimize2 size={13} />
          </button>
          <button
            className="icon-btn"
            title="刷新并同步"
            disabled={busy}
            onClick={refresh}
          >
            <RefreshCw size={13} className={busy ? "animate-spin" : ""} />
          </button>
          <button
            className="icon-btn"
            title="隐藏至托盘"
            onClick={() => action("hide")}
          >
            <X size={14} />
          </button>
        </div>
      </header>

      <nav className="w-tabs" aria-label="视图">
        {tabs.map(({ icon: Icon, label }, i) => (
          <button
            key={label}
            aria-current={page === i ? "page" : undefined}
            onClick={() => {
              setPage(i);
              bodyRef.current?.scrollTo(0, 0);
            }}
          >
            <Icon size={14} />
            {label}
            {i === 2 && status.error && <i className="tab-dot" />}
          </button>
        ))}
      </nav>

      <div ref={bodyRef} className="w-body">
        {notice && (
          <div className="notice mb-3">
            <CloudOff size={14} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate" title={notice}>
              {notice}
            </span>
            {error ? (
              <button onClick={() => warn("")}>
                <X size={13} />
              </button>
            ) : (
              <button onClick={() => setPage(2)}>设置</button>
            )}
          </div>
        )}

        {page !== 2 && provider !== "all" && (
          <div className="flex items-center mb-2.5">
            <button
              className="btn flat"
              onClick={() => select("all")}
              title="点击清除提供方筛选"
            >
              已筛选：{names[provider] || provider}
              <X size={12} />
            </button>
          </div>
        )}

        {page === 0 ? (
          <Overview
            {...{
              s,
              fmt,
              cfg,
              range,
              setRange,
              cost,
              setCost,
              select,
            }}
            openSettings={() => setPage(2)}
            scanSummary={status.scan_summary}
          />
        ) : page === 1 ? (
          <Details {...{ s, fmt, range, setRange, cost, setCost }} />
        ) : (
          <Settings {...{ info, s, fmt, save, action, scan, native }} />
        )}
      </div>

      <footer className="w-foot">
        <span className="flex items-center gap-1.5 truncate">
          <i className={"dot " + (notice ? "warning" : "")} />
          {s.env === cfg.env ? "本机" : "服务器"}
          {status.last_scan ? " · " + status.last_scan.slice(-8) : ""}
        </span>
        <span className="ml-auto shrink-0">
          1 USD ≈ {activeRate} CNY
          {cfg.auto_rate && status.rate_updated ? " · 实时" : ""}
        </span>
      </footer>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
