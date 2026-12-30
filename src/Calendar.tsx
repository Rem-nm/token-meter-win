import { useEffect, useRef, useState } from "react";
import { Flame } from "lucide-react";
import { calendar, color, Day, Format, step } from "./data";
import { Select } from "./ui";

export function Calendar({
  days,
  fmt,
  provider,
  mini = false,
}: {
  days: Day[];
  fmt: Format;
  provider: string;
  mini?: boolean;
}) {
  const [year, setYear] = useState(""),
    [picked, pick] = useState<Day>(),
    [hover, setHover] = useState<Day>();
  const scroller = useRef<HTMLDivElement>(null);
  const years = Array.from(new Set(days.map((d) => d.day.slice(0, 4))));
  const activeYear = years.includes(year) ? year : "";
  const grid = calendar(days, fmt, activeYear, mini ? 10 : 53);
  useEffect(() => {
    pick(undefined);
    setHover(undefined);
    if (scroller.current)
      scroller.current.scrollLeft = scroller.current.scrollWidth;
  }, [year, days]);
  if (!grid) return <p className="muted text-xs py-2">暂无热力图数据</p>;
  const show = hover || picked || days.find((d) => d.day === grid.stop);
  const shade = (n: number) =>
    n === 0
      ? "var(--track)"
      : provider === "all"
        ? ["", "#9be9a8", "#40c463", "#30a14e", "#216e39"][n]
        : "color-mix(in srgb, " +
          color(provider) +
          " " +
          n * 25 +
          "%, var(--paper))";
  const detail = (d: Day) =>
    d.day +
    " · " +
    d.tokens.toLocaleString("en-US") +
    " Token · " +
    fmt.money(d.cost_usd) +
    " · " +
    d.requests +
    " 次";
  return (
    <div className={mini ? "mini" : "calendar"}>
      {!mini && (
        <div className="flex items-center justify-between gap-2 mb-3">
          <span className="flex items-center gap-1.5 text-xs font-medium">
            <Flame size={15} className="accent" />
            连续 {grid.streak} 天 <small>活跃 {grid.active} 天</small>
          </span>
          <Select
            label="选择年份"
            options={{
              "": "最近 53 周",
              ...Object.fromEntries(years.map((y) => [y, y + " 年"])),
            }}
            value={activeYear}
            set={setYear}
          />
        </div>
      )}
      <div ref={scroller} className="overflow-x-auto pb-1">
        <div
          className="calendar-inner"
          style={{
            gridTemplateColumns:
              (mini ? "" : "22px ") +
              "repeat(" +
              grid.count +
              ",minmax(9px,1fr))",
          }}
        >
          {!mini &&
            Array.from({ length: grid.count }, (_, i) => {
              const d = step(grid.start, i * 7);
              return ((i === 0 && d.getUTCDate() <= 14) ||
                d.getUTCDate() <= 7) &&
                i < grid.count - 1 ? (
                <small key={i} style={{ gridRow: 1, gridColumn: i + 2 }}>
                  {d.getUTCMonth() + 1}月
                </small>
              ) : null;
            })}
          {!mini &&
            ["一", "三", "五", "日"].map((d, i) => (
              <small key={d} style={{ gridRow: 2 * i + 2, gridColumn: 1 }}>
                {d}
              </small>
            ))}
          {grid.cells.map((d, i) =>
            d ? (
              <button
                key={d.day}
                title={detail(d)}
                aria-label={detail(d)}
                aria-pressed={picked?.day === d.day}
                style={{
                  gridRow: (i % 7) + (mini ? 1 : 2),
                  gridColumn: Math.floor(i / 7) + (mini ? 1 : 2),
                  background: shade(grid.level(d)),
                }}
                onPointerEnter={() => setHover(d)}
                onPointerLeave={() => setHover(undefined)}
                onFocus={() => setHover(d)}
                onBlur={() => setHover(undefined)}
                onClick={() => pick(d)}
              />
            ) : null,
          )}
        </div>
      </div>
      {!mini && (
        <div className="flex flex-wrap justify-between items-center gap-2 mt-2">
          <span className="muted text-[11px] truncate">
            {show && detail(show)}
          </span>
          <small className="flex items-center gap-1 shrink-0">
            少{" "}
            {[0, 1, 2, 3, 4].map((n) => (
              <i
                className="size-2.5 rounded-[2px]"
                key={n}
                style={{ background: shade(n) }}
              />
            ))}{" "}
            多
          </small>
        </div>
      )}
    </div>
  );
}
