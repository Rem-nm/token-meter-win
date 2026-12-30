import type { ReactNode, ButtonHTMLAttributes } from "react";
import * as Switch from "@radix-ui/react-switch";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Check, ChevronDown, Monitor, Moon, Sun } from "lucide-react";

type ResizeDir =
  | "North"
  | "South"
  | "East"
  | "West"
  | "NorthEast"
  | "NorthWest"
  | "SouthEast"
  | "SouthWest";

const dirs: { dir: ResizeDir; cls: string }[] = [
  { dir: "North", cls: "rz rz-n" },
  { dir: "South", cls: "rz rz-s" },
  { dir: "East", cls: "rz rz-e" },
  { dir: "West", cls: "rz rz-w" },
  { dir: "NorthWest", cls: "rz rz-nw" },
  { dir: "NorthEast", cls: "rz rz-ne" },
  { dir: "SouthWest", cls: "rz rz-sw" },
  { dir: "SouthEast", cls: "rz rz-se" },
];

export function ResizeHandles() {
  if (!isTauri()) return null;
  const start = (dir: ResizeDir) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    getCurrentWindow()
      .startResizeDragging(dir)
      .catch(() => {});
  };
  return (
    <>
      {dirs.map(({ dir, cls }) => (
        <div key={dir} className={cls} onPointerDown={start(dir)} aria-hidden />
      ))}
      <div
        className="rz-grip"
        title="拖拽调整小组件大小"
        onPointerDown={start("SouthEast")}
        aria-hidden
      />
    </>
  );
}

export function Button({
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button className={"btn " + className} {...props} />;
}

export function Seg({
  opts,
  value,
  onChange,
  label,
}: {
  opts: Record<string, ReactNode>;
  value: string;
  onChange: (k: string) => void;
  label: string;
}) {
  return (
    <div className="segment" role="group" aria-label={label}>
      {Object.entries(opts).map(([k, v]) => (
        <button
          key={k}
          aria-pressed={value === k}
          title={typeof v === "string" ? v : k}
          onClick={() => onChange(k)}
        >
          {v}
        </button>
      ))}
    </div>
  );
}

export function Theme({
  value,
  set,
}: {
  value: string;
  set: (s: string) => void;
}) {
  return (
    <Seg
      label="外观"
      opts={{
        light: <Sun size={14} />,
        system: <Monitor size={14} />,
        dark: <Moon size={14} />,
      }}
      value={value}
      onChange={set}
    />
  );
}

export function Card({
  children,
  title,
  tools,
  className = "",
}: {
  children: ReactNode;
  title?: ReactNode;
  tools?: ReactNode;
  className?: string;
}) {
  return (
    <section className={"card " + className}>
      {title && (
        <div className="flex items-center justify-between gap-2 mb-3">
          <h2>{title}</h2>
          {tools}
        </div>
      )}
      {children}
    </section>
  );
}

export function Select({
  value,
  options,
  set,
  label,
}: {
  value: string;
  options: Record<string, string>;
  set: (s: string) => void;
  label: string;
}) {
  return (
    <label className="relative inline-flex items-center min-w-0">
      <select
        aria-label={label}
        value={value}
        onChange={(e) => set(e.target.value)}
      >
        {Object.entries(options).map(([k, n]) => (
          <option key={k} value={k}>
            {n}
          </option>
        ))}
      </select>
      <ChevronDown className="absolute right-2 pointer-events-none" size={13} />
    </label>
  );
}

export function Toggle({
  label,
  hint,
  checked,
  set,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  set: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center justify-between py-1.5 gap-3 cursor-pointer">
      <span className="min-w-0">
        <span className="block text-[13px] font-medium">{label}</span>
        {hint && <small className="block muted text-[11px]">{hint}</small>}
      </span>
      <Switch.Root
        aria-label={label}
        className="switch shrink-0"
        checked={checked}
        onCheckedChange={set}
      >
        <Switch.Thumb>
          <Check size={10} />
        </Switch.Thumb>
      </Switch.Root>
    </label>
  );
}

export function Bar({
  ratio,
  color = "var(--accent)",
}: {
  ratio: number;
  color?: string;
}) {
  return (
    <div className="bar">
      <i
        style={{
          width: Math.min(100, (ratio || 0) * 100) + "%",
          background: color,
        }}
      />
    </div>
  );
}

export function Logo() {
  return (
    <svg className="logo" viewBox="0 0 128 128" aria-hidden="true">
      <defs>
        <linearGradient id="slate" x2="0.6" y2="1">
          <stop stopColor="#1C1B29" />
          <stop offset="1" stopColor="#111018" />
        </linearGradient>
      </defs>
      <rect width="128" height="128" rx="31" fill="url(#slate)" />
      <g strokeWidth="9" strokeLinecap="round" fill="none">
        <path d="M30 87 A38 38 0 0 1 84 36" stroke="white" />
        <path d="M95 47 A38 38 0 0 1 98 87" stroke="#8B7CFF" />
      </g>
      <rect x="43" y="72" width="11" height="26" rx="5.5" fill="white" />
      <rect x="59" y="60" width="11" height="38" rx="5.5" fill="white" />
      <rect x="75" y="48" width="11" height="50" rx="5.5" fill="#8B7CFF" />
    </svg>
  );
}
