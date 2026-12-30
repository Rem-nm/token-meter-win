import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import ts from "typescript";

const source = fs.readFileSync(
  new URL("../src/data.ts", import.meta.url),
  "utf8",
);
const js = ts.transpileModule(source, {
  compilerOptions: {
    module: ts.ModuleKind.ESNext,
    target: ts.ScriptTarget.ES2022,
  },
}).outputText;
const data = await import(
  "data:text/javascript;base64," + Buffer.from(js).toString("base64")
);
const fmt = data.format(data.defaults, 6.7, false);

test("53 Monday-first weeks include the last day for every weekday", () => {
  for (let offset = 0; offset < 7; offset++) {
    const start = new Date("2025-12-20T00:00:00Z");
    const days = Array.from({ length: 375 }, (_, i) => {
      const day = data.iso(data.step(start, i + offset));
      return { day, tokens: i + 1, cost_usd: (i + 1) / 1000, requests: 1 };
    });
    const grid = data.calendar(days, fmt, "");
    assert.equal(grid.count, 53);
    assert.equal(grid.start.getUTCDay(), 1);
    assert.equal(grid.stop, days.at(-1).day);
    assert(grid.cells.some((c) => c?.day === grid.stop));
    assert.equal(
      grid.cells.filter((c) => c && c.day > grid.stop).length,
      0,
    );
  }
});

test("year filter, streaks and quartiles use the active metric", () => {
  const days = [
    { day: "2025-12-31", tokens: 500, cost_usd: 1, requests: 1 },
    { day: "2026-01-01", tokens: 10, cost_usd: 10, requests: 1 },
    { day: "2026-01-02", tokens: 100, cost_usd: 0, requests: 1 },
    { day: "2026-01-03", tokens: 200, cost_usd: 1, requests: 1 },
    { day: "2026-01-04", tokens: 300, cost_usd: 2, requests: 1 },
    { day: "2026-01-05", tokens: 400, cost_usd: 3, requests: 1 },
  ];
  const byToken = data.calendar(days, data.format(data.defaults, 6.7, false), "2026");
  assert.equal(byToken.streak, 5);
  assert.equal(byToken.active, 5);
  assert.equal(byToken.level(days[1]), 1);
  assert.equal(byToken.level(days[5]), 4);

  const byCost = data.calendar(days, data.format(data.defaults, 6.7, true), "2026");
  assert.equal(byCost.streak, 3);
  assert.equal(byCost.active, 4);
  assert.equal(byCost.level(days[2]), 0);
  assert.equal(byCost.level(days[1]), 4);
});

test("emptySummary returns clean zero baseline without demo data", () => {
  const s = data.emptySummary("win-pc", 6.6822);
  assert.equal(s.env, "win-pc");
  assert.equal(s.usd_cny_rate, 6.6822);
  assert.equal(s.headline.total_tokens, 0);
  assert.equal(s.by_model.length, 0);
  assert.equal(typeof data.preview, "undefined");
});

test("chart selects six by token volume and keeps an active platform", () => {
  const s = data.emptySummary("win-pc", 1);
  s.headline.providers = Array.from({ length: 8 }, (_, tokens) => ({
    id: String(tokens), tokens, cost_usd: 10 - tokens,
  }));
  assert.deepEqual(data.chartIds(s), ["7", "6", "5", "4", "3", "2"]);
  s.provider = "1";
  assert.deepEqual(data.chartIds(s), ["1"]);
  assert.equal(data.color("codex"), "var(--ink)");
  assert.ok(data.color("new-agent").includes("light-dark"));
});

test("projection follows the UTC+8 calendar including leap years", () => {
  assert.equal(data.projectionFactor("2024-01-31T16:00:00Z"), 29);
  assert.equal(data.projectionFactor("2024-02-29T15:59:59Z"), 1);
  assert.equal(data.projectionFactor("2024-02-29T16:00:00Z"), 31);
});
