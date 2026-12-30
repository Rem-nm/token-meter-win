import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Activity,
  ArrowLeft,
  ChartPie,
  ChevronDown,
  CloudOff,
  FlaskConical,
  Layers3,
  LayoutDashboard,
  Monitor,
  PanelsTopLeft,
  RefreshCw,
  Settings2,
  X,
} from "lucide-react";
import {
  Config,
  defaults,
  Info,
  Summary,
  format,
  names,
  preview,
  ranges,
} from "./data";
import { Button, Logo, Seg, Theme } from "./ui";
import { Overview, Details } from "./Usage";
import { Widget } from "./Widget";
import { Settings } from "./Settings";
import "./style.css";

const native = isTauri(),
  widget = new URLSearchParams(location.search).has("widget");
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
    error: "",
    logs: [],
  },
};
const pages = [
  { label: "总览", title: "用量总览", icon: LayoutDashboard },
  { label: "明细", title: "用量明细", icon: Layers3 },
  { label: "预算与设置", title: "预算与设置", icon: Settings2 },
];
const getReport = (
  range: string,
  env: string,
  provider: string,
  refresh = false,
) => invoke<Summary>("report", { range, env, provider, refresh });
function App() {
  const [info, setInfo] = useState<Info>(initial),
    cfg = info.config,
    status = info.status;
  const [ready, setReady] = useState(!native),
    [page, setPage] = useState(0),
    [demo, setDemo] = useState(!native);
  const [range, setRange] = useState(widget ? "90d" : "7d"),
    [cost, setCost] = useState(false);
  const [selection, choose] = useState(""),
    env = selection || cfg.env;
  const [provider, select] = useState("all"),
    [envs, setEnvs] = useState<string[]>([]);
  const [s, setSummary] = useState<Summary>(),
    [rev, update] = useState(0);
  const [error, warn] = useState(""),
    [fallback, setFallback] = useState(""),
    [loading, setLoading] = useState(false);
  const force = useRef(false);
  const busy = !demo && (loading || status.busy);
  const reload = () => update((v) => v + 1);
  const refresh = () => {
    if (demo) {
      reload();
      return;
    }
    force.current = env !== cfg.env;
    if (force.current) reload();
    scan(false);
  };
  const scan = (full: boolean) => {
    if (native) invoke("scan", { full }).catch((e) => warn(String(e)));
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
    if (!native) {
      warn("请在 Windows 桌面应用中使用此功能");
      return;
    }
    invoke("action", { name }).catch((e) => warn(String(e)));
  };
  useEffect(() => {
    if (!native) return;
    async function fetchInfo(refresh: boolean) {
      try {
        setInfo(await invoke<Info>("info"));
        setReady(true);
        if (refresh) reload();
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
    if (!cfg.server || demo || widget || env !== cfg.env) return;
    let current = true;
    getReport("24h", "all", "all")
      .then((d) => {
        if (current) setEnvs(d.filters.envs);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [cfg.server, cfg.env, demo, env, status.last_sync]);
  const filter = page === 2 ? "all" : provider;
  useEffect(() => {
    if (!ready) return;
    let active = true;
    const refresh = force.current;
    force.current = false;
    async function load() {
      setLoading(true);
      try {
        let d: Summary,
          reason = "";
        if (demo) d = preview(range, filter, env);
        else {
          try {
            if (env !== cfg.env && !cfg.server) throw Error("请先配置服务器");
            d = await getReport(range, env, filter, refresh);
            if (env !== cfg.env) setEnvs(d.filters.envs);
          } catch (e) {
            if (env === cfg.env) throw e;
            reason = String(e);
            d = await getReport(range, cfg.env, filter);
          }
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
  }, [range, env, cfg.env, cfg.server, filter, rev, demo, ready]);
  const switchDemo = () => {
    setDemo((v) => !v);
    choose("");
    select("all");
    setPage(0);
    warn("");
    setSummary(undefined);
  };
  if (!s) return <div className="loading">{error || "正在读取用量…"}</div>;
  const activeRate = demo
    ? s.usd_cny_rate
    : cfg.auto_rate
      ? cfg.rate
      : s.env === cfg.env
        ? cfg.rate
        : s.usd_cny_rate;
  const fmt = format(cfg, activeRate, cost);
  if (widget)
    return (
      <Widget
        {...{ s, fmt, cfg, env, choose, action, refresh, busy }}
        notice={
          demo ? "演示" : fallback ? "仅本机" : status.error ? "同步异常" : ""
        }
      />
    );
  const options = [
    ...new Set([
      cfg.env,
      "all",
      ...(demo ? ["demo-lab"] : cfg.server ? envs : []),
    ]),
  ];
  const option = (id: string) =>
    id === cfg.env ? "本机 · " + cfg.env : id === "all" ? "全部设备" : id;
  const setConfig = (c: Partial<Config>) =>
    save({ ...cfg, ...c }).catch((e) => warn(String(e)));
  const notice =
    error ||
    (fallback ? "已回退至本机数据 · " + fallback : !demo ? status.error : "");
  return (
    <div className="shell">
      <aside>
        <div className="brand">
          <Logo />
          TokenMeter
        </div>
        <label className="device">
          <Monitor size={17} />
          <span className="truncate">{option(env)}</span>
          <ChevronDown size={14} className="ml-auto" />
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
                {option(id)}
              </option>
            ))}
          </select>
        </label>
        <nav>
          {pages.map(({ icon: Icon, label }, i) => (
            <button
              key={i}
              aria-current={page === i ? "page" : undefined}
              onClick={() => {
                setPage(i);
                document.querySelector("main")?.scrollTo(0, 0);
              }}
            >
              <Icon size={18} />
              {label}
            </button>
          ))}
        </nav>
        <div className="mt-auto space-y-1">
          <button
            className="side-link"
            onClick={() => action(cfg.widget ? "hide" : "show")}
          >
            <PanelsTopLeft size={17} />
            {cfg.widget ? "隐藏" : "显示"}小组件
          </button>
          {native && (
            <button className="side-link" onClick={switchDemo}>
              {demo ? <ArrowLeft size={17} /> : <FlaskConical size={17} />}
              {demo ? "退出演示" : "预览演示数据"}
            </button>
          )}
          <div className="side-status">
            <div className="flex items-center gap-2">
              <i className={"dot " + (notice ? "warning" : "")} />
              {demo
                ? "离线演示"
                : busy
                  ? "正在更新"
                  : status.error
                    ? "同步异常"
                    : cfg.server
                      ? "已配置同步"
                      : "本机模式"}
            </div>
            <small>
              {demo
                ? "模拟数据 · 不上报"
                : status.last_scan
                  ? "扫描于 " + status.last_scan.slice(-8)
                  : "等待首次扫描"}
            </small>
          </div>
          <Theme value={cfg.theme} set={(theme) => setConfig({ theme })} />
        </div>
      </aside>
      <main>
        <div className="content">
          <header className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <h1>{pages[page].title}</h1>
              {demo && (
                <span className="badge">
                  <FlaskConical size={13} />
                  演示
                </span>
              )}
            </div>
            <div className="flex items-center gap-3">
              <Seg
                label="货币"
                opts={{ USD: "USD", CNY: "CNY" }}
                value={cfg.currency}
                onChange={(currency) => setConfig({ currency })}
              />
              <Button title="刷新用量" disabled={busy} onClick={refresh}>
                <RefreshCw size={15} className={busy ? "animate-spin" : ""} />
                {busy ? "更新中" : "刷新"}
              </Button>
            </div>
          </header>
          {notice && (
            <div className="notice">
              <CloudOff size={16} />
              {notice}
              {error ? (
                <button onClick={() => warn("")}>
                  <X size={15} />
                </button>
              ) : (
                <button onClick={() => setPage(2)}>设置</button>
              )}
            </div>
          )}
          {page !== 2 ? (
            <>
              <div className="tools">
                <Seg
                  label="时段"
                  opts={ranges}
                  value={range}
                  onChange={setRange}
                />
                {provider !== "all" && (
                  <Button className="flat" onClick={() => select("all")}>
                    {names[provider] || provider}
                    <X size={12} />
                  </Button>
                )}
                <div className="ml-auto">
                  <Seg
                    label="指标"
                    value={cost ? "cost" : "token"}
                    opts={{ token: "Token", cost: "费用" }}
                    onChange={(v) => setCost(v === "cost")}
                  />
                </div>
              </div>
              {!s.headline.total_tokens && !demo && !busy && (
                <div className="notice">
                  <Activity size={16} />
                  当前范围内暂无用量。
                  <button onClick={switchDemo}>预览演示数据</button>
                </div>
              )}
              {page === 0 ? (
                <Overview {...{ s, fmt, select }} />
              ) : (
                <Details {...{ s, fmt }} />
              )}
              <footer>
                <ChartPie size={13} />{" "}
                {demo
                  ? "模拟用量"
                  : s.env === cfg.env
                    ? "本机统计"
                    : "服务器统计"}{" "}
                · UTC+8
                <span className="ml-auto">
                  1 USD ≈ {activeRate} CNY
                  {!demo && cfg.auto_rate && status.rate_updated
                    ? " · 实时"
                    : ""}
                </span>
              </footer>
            </>
          ) : (
            <Settings {...{ info, s, fmt, save, action, scan, native, demo }} />
          )}
        </div>
      </main>
    </div>
  );
}
if (widget) document.documentElement.classList.add("floating");
createRoot(document.getElementById("root")!).render(<App />);
