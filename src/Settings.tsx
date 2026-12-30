import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  BadgeDollarSign,
  Cloud,
  MonitorCog,
  RotateCcw,
  RefreshCw,
  Save,
} from "lucide-react";
import { Bar, Button, Card, Theme, Toggle } from "./ui";
import { Config, Format, Info, percent, Summary } from "./data";

export function Settings({
  info,
  s,
  fmt,
  save,
  action,
  scan,
  native,
  demo,
}: {
  info: Info;
  s: Summary;
  fmt: Format;
  save: (c: Config, t?: string) => Promise<void>;
  action: (v: string) => void;
  scan: (v: boolean) => void;
  native: boolean;
  demo: boolean;
}) {
  const [draft, setDraft] = useState<Partial<Config>>({});
  const [token, setToken] = useState(""),
    [msg, message] = useState(""),
    [waiting, setWaiting] = useState(false);
  const cfg = { ...info.config, ...draft };
  const set = (v: Partial<Config>) => setDraft({ ...draft, ...v });
  const b = s.budget_metrics,
    date = new Date(new Date(s.generated_at).getTime() + 8 * 3600000),
    days = new Date(
      Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0),
    ).getUTCDate();
  const projected = (b.month_cost_usd / date.getUTCDate()) * days;
  const factor = cfg.currency === "USD" ? 1 : fmt.factor;
  async function submit(test: boolean) {
    message("");
    setWaiting(true);
    try {
      if (test) {
        if (!native) throw Error("请在桌面应用中测试连接");
        await invoke("test_connection", { server: cfg.server.trim(), token });
        message("连接成功，已验证授权和 24 小时用量");
      } else {
        await save(
          { ...cfg, server: cfg.server.trim(), env: cfg.env.trim() },
          token,
        );
        setDraft({});
        setToken("");
        message("设置已保存");
      }
    } catch (e) {
      message(String(e));
    } finally {
      setWaiting(false);
    }
  }
  return (
    <div className="settings space-y-4">
      <Card
        title={
          <>
            <BadgeDollarSign size={18} />
            费用预算
          </>
        }
        tools={<small>预计月底 {fmt.money(projected)}</small>}
      >
        <div className="grid grid-cols-2 gap-6">
          {(["daily", "monthly"] as const).map((key, i) => {
            const value = i ? b.month_cost_usd : b.today_cost_usd,
              limit = cfg[key];
            return (
              <div key={key} className="space-y-3">
                <div className="flex items-center justify-between">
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
                  {i ? "每月" : "每日"}上限 ({cfg.currency})
                  <input
                    type="number"
                    step=".01"
                    min="0"
                    placeholder="0 表示不限"
                    value={limit ? Number((limit * factor).toFixed(2)) : ""}
                    onChange={(e) =>
                      set({ [key]: Number(e.target.value) / factor })
                    }
                  />
                </label>
              </div>
            );
          })}
        </div>
        <p className="hint">
          按本月日均费用预测，预算以 USD 保存，仅用于提醒。
          {demo ? "当前显示演示用量。" : ""}
        </p>
      </Card>
      <div className="grid grid-cols-2 gap-4">
        <Card
          title={
            <>
              <Cloud size={18} />
              服务器与同步
            </>
          }
        >
          <div className="space-y-3">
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
            <div className="grid grid-cols-2 gap-3">
              <label className="field">
                本机环境名
                <input
                  maxLength={256}
                  value={cfg.env}
                  onChange={(e) => set({ env: e.target.value })}
                />
              </label>
              <label className="field">
                同步间隔（分钟）
                <input
                  type="number"
                  min={1}
                  max={1440}
                  value={cfg.minutes || ""}
                  onChange={(e) => set({ minutes: +e.target.value })}
                />
              </label>
            </div>
            <label className="field">
              自定义 Codex 目录（可选，支持 WSL 路径）
              <input
                disabled={!native}
                placeholder="默认自动扫描 %USERPROFILE%\.codex 与 %CODEX_HOME%"
                value={cfg.extra_codex_dir}
                onChange={(e) => set({ extra_codex_dir: e.target.value })}
              />
            </label>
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
            <p className="hint">
              {native
                ? "保存连接后自动上报小时汇总及会话 ID。留空仅在本机统计。"
                : "浏览器仅预览界面，桌面功能需在 Windows 应用中使用。"}
            </p>
          </div>
        </Card>
        <Card
          title={
            <>
              <MonitorCog size={18} />
              桌面与外观
            </>
          }
        >
          <div className="flex items-center justify-between mb-3">
            主题
            <Theme value={cfg.theme} set={(theme) => set({ theme })} />
          </div>
          <Toggle
            label="自动获取实时汇率"
            checked={cfg.auto_rate}
            set={(auto_rate) => set({ auto_rate })}
          />
          <div className="flex items-end gap-2 mb-2">
            <label className="field flex-1">
              USD 兑换 CNY 汇率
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
                    message(`已获取实时汇率：1 USD = ${r.rate} CNY (${r.source})`);
                  } catch (e) {
                    message(String(e));
                  } finally {
                    setWaiting(false);
                  }
                }}
              >
                <RefreshCw size={14} />
                刷新
              </Button>
            )}
          </div>
          <Toggle
            label="开机自启"
            checked={info.autostart}
            set={() => action("autostart")}
          />
          <Toggle
            label="显示桌面小组件"
            checked={cfg.widget}
            set={(widget) => set({ widget })}
          />
          <Toggle
            label="小组件置顶"
            checked={cfg.top}
            set={(top) => set({ top })}
          />
          <label className="flex gap-3 items-center my-3">
            不透明度
            <input
              className="w-0 flex-1"
              type="range"
              min=".4"
              max="1"
              step=".01"
              value={cfg.opacity}
              onChange={(e) => set({ opacity: +e.target.value })}
            />
            {Math.round(cfg.opacity * 100)}%
          </label>
          <Button onClick={() => action("reset")}>
            <RotateCcw size={14} />
            重置位置
          </Button>
        </Card>
      </div>
      <div className="savebar">
        <span role="status">{waiting ? "处理中…" : msg}</span>
        <Button
          className="primary"
          disabled={waiting}
          onClick={() => submit(false)}
        >
          <Save size={15} />
          保存设置
        </Button>
      </div>
      <Card
        title="同步记录"
        tools={
          <div className="flex gap-2">
            <Button
              disabled={info.status.busy || demo}
              onClick={() => scan(false)}
            >
              <RefreshCw size={14} />
              立即扫描
            </Button>
            <Button
              disabled={info.status.busy || demo}
              onClick={() => scan(true)}
            >
              全量同步
            </Button>
          </div>
        }
      >
        <small>
          上次扫描 {info.status.last_scan || "—"}　上次同步{" "}
          {info.status.last_sync || "—"}
          {info.status.scan_summary
            ? `　·　已识别文件：${info.status.scan_summary}`
            : ""}
        </small>
        <div className="logs">
          {info.status.logs.map((log, i) => (
            <div key={i}>{log}</div>
          ))}
          {!info.status.logs.length && "暂无记录"}
        </div>
      </Card>
    </div>
  );
}
