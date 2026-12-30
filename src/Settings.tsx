import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  BadgeDollarSign,
  Cloud,
  FolderSearch,
  Plus,
  X,
  Power,
  RefreshCw,
  RotateCcw,
  Save,
  SlidersHorizontal,
} from "lucide-react";
import { Bar, Button, Card, Theme, Toggle } from "./ui";
import { Config, Format, Info, color, names, percent, Summary } from "./data";

export function Settings({
  info,
  s,
  fmt,
  save,
  action,
  scan,
  native,
}: {
  info: Info;
  s: Summary;
  fmt: Format;
  save: (c: Config, t?: string) => Promise<void>;
  action: (v: string) => void;
  scan: (v: boolean) => void;
  native: boolean;
}) {
  const [draft, setDraft] = useState<Partial<Config>>({});
  const [token, setToken] = useState(""),
    [msg, message] = useState(""),
    [waiting, setWaiting] = useState(false);
  const committedRef = useRef(info.config);
  const quickQueue = useRef(Promise.resolve());
  useEffect(() => {
    committedRef.current = info.config;
  }, [info.config]);
  const cfg = { ...info.config, ...draft };
  const set = (v: Partial<Config>) => setDraft((old) => ({ ...old, ...v }));
  const b = s.budget_metrics;

  function enqueueSave(fn: () => Promise<void>) {
    const p = quickQueue.current.then(fn, fn);
    quickQueue.current = p.catch(() => {});
    return p;
  }

  async function submit(test: boolean) {
    message("");
    setWaiting(true);
    try {
      if (test) {
        if (!native) throw Error("请在桌面应用中测试连接");
        await invoke("test_connection", { server: cfg.server.trim(), token });
        message("连接成功，已验证授权与 24 小时用量");
      } else {
        const snapDraft = { ...draft };
        const snapToken = token;
        await enqueueSave(async () => {
          const merged = { ...committedRef.current, ...snapDraft };
          const nextCfg = {
            ...merged,
            server: merged.server.trim(),
            env: merged.env.trim(),
            extra_dirs: [
              ...new Set(
                merged.extra_dirs.map((v) => v.trim()).filter(Boolean),
              ),
            ],
          };
          await save(nextCfg, snapToken);
          committedRef.current = nextCfg;
          setDraft((old) => {
            const next = { ...old };
            for (const k of Object.keys(snapDraft) as (keyof Config)[]) {
              if (next[k] === snapDraft[k]) delete next[k];
            }
            return next;
          });
          setToken("");
          message("设置已保存");
        });
      }
    } catch (e) {
      message(String(e));
    } finally {
      setWaiting(false);
    }
  }

  function quickSave(patch: Partial<Config>) {
    enqueueSave(async () => {
      const nextCfg = { ...committedRef.current, ...patch };
      try {
        await save(nextCfg);
        committedRef.current = nextCfg;
        setDraft((old) => {
          const next = { ...old };
          for (const k of Object.keys(patch) as (keyof Config)[]) {
            if (next[k] === patch[k]) delete next[k];
          }
          return next;
        });
      } catch (e) {
        message(String(e));
      }
    });
  }

  return (
    <div className="stack settings">
      <Card
        title={
          <>
            <Power size={15} />
            启动与浮窗
          </>
        }
      >
        <Toggle
          label="开机自启"
          hint="登录后静默驻留系统托盘（--autostart）"
          checked={info.autostart}
          set={() => action("autostart")}
        />
        <Toggle
          label="启动时自动显示浮窗"
          hint="关闭时默认仅托盘静默运行，单击托盘图标唤出"
          checked={info.config.show_on_start}
          set={() => action("show_on_start")}
        />
        <Toggle
          label="浮窗置顶"
          checked={info.config.top}
          set={() => action("pin")}
        />
        <div className="flex items-center justify-between gap-2 py-1.5">
          <span className="text-[13px] font-medium">主题</span>
          <Theme
            value={cfg.theme}
            set={(theme) => {
              set({ theme });
              quickSave({ theme });
            }}
          />
        </div>
        <label className="flex gap-2.5 items-center py-1.5 text-[13px]">
          <span className="font-medium shrink-0">不透明度</span>
          <input
            className="w-0 flex-1"
            type="range"
            min=".4"
            max="1"
            step=".01"
            value={cfg.opacity}
            onChange={(e) => set({ opacity: +e.target.value })}
            onPointerUp={() => quickSave({ opacity: cfg.opacity })}
          />
          <small className="w-9 text-right">
            {Math.round(cfg.opacity * 100)}%
          </small>
        </label>
        <div className="flex gap-2 pt-1.5">
          <Button onClick={() => action("reset")}>
            <RotateCcw size={13} />
            重置位置与大小
          </Button>
          <Button className="flat ml-auto" onClick={() => action("quit")}>
            退出程序
          </Button>
        </div>
      </Card>

      <Card
        title={
          <>
            <SlidersHorizontal size={15} />
            实时汇率
          </>
        }
      >
        <Toggle
          label="自动获取实时汇率"
          hint="启动及每 6 小时自动更新 USD→CNY"
          checked={cfg.auto_rate}
          set={(auto_rate) => {
            set({ auto_rate });
            quickSave({ auto_rate });
          }}
        />
        <div className="flex items-end gap-2 mt-1">
          <label className="field flex-1">
            1 USD 兑换 CNY
            {cfg.auto_rate && info.status.rate_updated
              ? ` · 实时 (${info.status.rate_updated.slice(-8)})`
              : ""}
            <input
              type="number"
              min=".01"
              step=".0001"
              disabled={cfg.auto_rate}
              value={cfg.rate || ""}
              onChange={(e) => set({ rate: +e.target.value })}
            />
          </label>
          {native && (
            <Button
              disabled={waiting}
              onClick={async () => {
                message("");
                setWaiting(true);
                try {
                  const r = await invoke<{ rate: number; source: string }>(
                    "refresh_rate",
                  );
                  set({ rate: r.rate });
                  message(`实时汇率：1 USD = ${r.rate} CNY (${r.source})`);
                } catch (e) {
                  message(String(e));
                } finally {
                  setWaiting(false);
                }
              }}
            >
              <RefreshCw size={13} />
              刷新
            </Button>
          )}
        </div>
      </Card>

      <Card
        title={
          <>
            <Cloud size={15} />
            服务器与同步
          </>
        }
      >
        <div className="space-y-2.5">
          <label className="field">
            服务器地址
            <input
              type="url"
              disabled={!native}
              placeholder="https://usage.example.com"
              value={cfg.server}
              onChange={(e) => set({ server: e.target.value })}
            />
          </label>
          <label className="field">
            API Token
            <input
              type="password"
              autoComplete="off"
              disabled={!native}
              placeholder={
                info.config.server
                  ? "留空保留现有凭据"
                  : "保存在 Windows 凭据管理器"
              }
              value={token}
              onChange={(e) => setToken(e.target.value)}
            />
          </label>
          <div className="grid grid-cols-2 gap-2.5">
            <label className="field">
              本机环境名
              <input
                maxLength={256}
                value={cfg.env}
                onChange={(e) => set({ env: e.target.value })}
              />
            </label>
            <label className="field">
              同步间隔（分）
              <input
                type="number"
                min={1}
                max={1440}
                value={cfg.minutes || ""}
                onChange={(e) => set({ minutes: +e.target.value })}
              />
            </label>
          </div>
          <div className="flex gap-2">
            <Button
              disabled={!cfg.server || waiting}
              onClick={() => submit(true)}
            >
              测试连接
            </Button>
            {cfg.server && (
              <Button
                className="flat"
                onClick={() => {
                  set({ server: "" });
                  setToken("");
                }}
              >
                清除连接
              </Button>
            )}
          </div>
        </div>
      </Card>

      <Card
        title={
          <>
            <FolderSearch size={15} />
            平台与扫描诊断
          </>
        }
        tools={
          <div className="flex gap-1.5">
            <Button disabled={info.status.busy} onClick={() => scan(false)}>
              <RefreshCw size={13} />
              扫描
            </Button>
            <Button disabled={info.status.busy} onClick={() => scan(true)}>
              全量同步
            </Button>
          </div>
        }
      >
        <small>{info.status.scan_summary || "等待首次扫描"}</small>
        <div className="platform-list">
          {info.status.platforms.map((p) => (
            <div key={p.provider} title={p.roots.join("\n")}>
              <i className="dot" style={{ background: color(p.provider) }} />
              {p.display_name}
              <small className="ml-auto">
                {p.files} 个文件 · {p.buckets} 个分组
              </small>
            </div>
          ))}
        </div>
        <details className="my-3">
          <summary>扫描目录 ({info.status.scan_roots.length})</summary>
          <div className="roots">
            {info.status.scan_roots.map((r, i) => (
              <div key={i} className="root-row">
                <span>
                  [
                  {info.status.platforms.find((p) => p.provider === r.provider)
                    ?.display_name ||
                    names[r.provider] ||
                    r.provider}
                  ] {r.path}
                </span>
                <b>{r.files}</b>
              </div>
            ))}
          </div>
        </details>
        <div className="flex items-center justify-between mb-1">
          <b>自定义扫描目录</b>
          <Button
            className="flat"
            onClick={() => set({ extra_dirs: [...cfg.extra_dirs, ""] })}
          >
            <Plus size={13} />
            添加路径
          </Button>
        </div>
        <small>
          支持 Codex 日志目录、用户主目录和 WSL UNC 路径，保存后生效。
        </small>
        {cfg.extra_dirs.map((dir, i) => (
          <div className="flex items-center gap-2 mt-2" key={i}>
            <label className="field flex-1">
              <input
                aria-label={"扫描目录 " + (i + 1)}
                value={dir}
                placeholder="输入完整路径"
                onChange={(e) =>
                  set({
                    extra_dirs: cfg.extra_dirs.map((d, j) =>
                      i === j ? e.target.value : d,
                    ),
                  })
                }
              />
            </label>
            <Button
              title="移除路径"
              onClick={() =>
                set({ extra_dirs: cfg.extra_dirs.filter((_, j) => i !== j) })
              }
            >
              <X size={14} />
            </Button>
          </div>
        ))}
        <h3 className="mt-4 mb-1 font-semibold">最近日志</h3>
        <small className="block mb-1">
          上次扫描 {info.status.last_scan || "—"} · 上次同步{" "}
          {info.status.last_sync || "—"}
        </small>
        <div className="logs">
          {info.status.logs.map((log, i) => (
            <div key={i}>{log}</div>
          ))}
          {!info.status.logs.length && "暂无记录"}
        </div>
      </Card>

      <Card
        title={
          <>
            <BadgeDollarSign size={15} />
            <span id="budget-settings">费用预算</span>
          </>
        }
      >
        <div className="space-y-3">
          {(["daily", "monthly"] as const).map((key, i) => {
            const value = i ? b.month_cost_usd : b.today_cost_usd,
              limit = cfg[key];
            return (
              <div key={key} className="space-y-1.5">
                <div className="flex items-center justify-between text-xs">
                  <b>
                    {i ? "本月" : "今日"} {fmt.money(value)}
                  </b>
                  <small>{limit ? percent(value / limit) : "未设上限"}</small>
                </div>
                <Bar
                  ratio={limit ? value / limit : 0}
                  color={limit && value > limit ? "#e24545" : "var(--accent)"}
                />
                <label className="field">
                  {i ? "每月" : "每日"}费用上限 (USD)
                  <input
                    type="number"
                    step=".01"
                    min="0"
                    placeholder="0 表示不限"
                    value={limit || ""}
                    onChange={(e) => set({ [key]: Number(e.target.value) })}
                  />
                </label>
                <label className="field">
                  {i ? "每月" : "每日"} Token 上限
                  <input
                    type="number"
                    step="1"
                    min="0"
                    placeholder="0 表示不限"
                    value={(i ? cfg.monthly_tokens : cfg.daily_tokens) || ""}
                    onChange={(e) =>
                      set({
                        [i ? "monthly_tokens" : "daily_tokens"]: Math.max(
                          0,
                          Math.floor(+e.target.value),
                        ),
                      })
                    }
                  />
                </label>
              </div>
            );
          })}
        </div>
      </Card>
      <div className="savebar">
        <span role="status" className="truncate">
          {waiting ? "处理中…" : msg}
        </span>
        <Button
          className="primary shrink-0"
          disabled={waiting}
          onClick={() => submit(false)}
        >
          <Save size={14} />
          保存设置
        </Button>
      </div>
    </div>
  );
}
