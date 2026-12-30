import type { ReactNode, ButtonHTMLAttributes } from "react";
import * as Switch from "@radix-ui/react-switch";
import { Check, ChevronDown, Monitor, Moon, Sun } from "lucide-react";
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
        light: <Sun size={16} />,
        system: <Monitor size={16} />,
        dark: <Moon size={16} />,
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
        <div className="flex items-center justify-between gap-2 mb-4">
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
      <ChevronDown className="absolute right-2 pointer-events-none" size={14} />
    </label>
  );
}
export function Toggle({
  label,
  checked,
  set,
}: {
  label: string;
  checked: boolean;
  set: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center justify-between py-2 gap-3">
      {label}
      <Switch.Root
        aria-label={label}
        className="switch"
        checked={checked}
        onCheckedChange={set}
      >
        <Switch.Thumb>
          <Check size={11} />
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
    <span className="logo" aria-hidden>
      <i />
      <i />
      <i />
    </span>
  );
}
