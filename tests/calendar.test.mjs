import test from "node:test";
import assert from "node:assert/strict";
import { calendar, defaults, format, iso, step, preview } from "../src/data.ts";

const fmt = format(defaults, 7.25, false);
function days(end, n) {
  return Array.from({ length: n }, (_, i) => ({
    day: iso(step(new Date(end), i - n + 1)),
    tokens: 1,
    cost_usd: 0,
    requests: 1,
  }));
}
test("53 Monday-first weeks include the last day for every weekday", () => {
  for (let i = 1; i <= 7; i++) {
    const input = days("2026-01-0" + i, 365);
    const grid = calendar(input, fmt, "");
    assert.equal(grid.count, 53);
    assert.equal(grid.cells.length, 371);
    assert.equal(grid.start.getUTCDay(), 1);
    assert.equal(grid.cells.filter(Boolean).length, 365);
    assert.equal(grid.cells.filter(Boolean).at(-1).day, input.at(-1).day);
    assert.equal(calendar(input, fmt, "", 7).cells.length, 49);
  }
});
test("year filter, streaks and quartiles use the active metric", () => {
  const input = days("2026-01-04", 400);
  input.slice(-4).forEach((d, i) => (d.tokens = i + 1));
  const grid = calendar(input, fmt, "2026");
  assert.equal(grid.active, 4);
  assert.deepEqual(grid.cells.filter(Boolean).map(grid.level), [1, 2, 3, 4]);
  assert.equal(calendar(input, fmt, "2025").active, 365);
  input.at(-3).tokens = 0;
  assert.equal(calendar(input, fmt, "2026").streak, 2);
  assert.equal(calendar(input, format(defaults, 7.25, true), "2026").streak, 0);
});
test("demo chart conserves tokens across ranges", () => {
  for (const r of ["24h", "7d", "30d", "90d", "all"]) {
    const s = preview(r, "all", "win-pc");
    assert.equal(
      s.headline.total_tokens,
      s.series.reduce((a, b) => a + b.total_tokens, 0),
    );
    assert.equal(
      s.headline.total_tokens,
      Object.values(s.breakdown).reduce((a, b) => a + b, 0),
    );
  }
});
