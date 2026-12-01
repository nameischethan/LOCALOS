import test from "node:test";
import assert from "node:assert/strict";
import {
  baseName,
  formatBytes,
  formatEta,
  formatSpeed,
  isValidPort,
  joinRel,
  looksLikeIp,
  parentRel,
  percent,
  pluralize,
  timeAgo,
} from "../../src/utils/format.ts";
import { pointInRect, targetAt, toCssPoint } from "../../src/utils/dropTarget.ts";
import { createStore } from "../../src/store/createStore.ts";

test("formatBytes", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(1023), "1023 B");
  assert.equal(formatBytes(1024), "1.0 KB");
  assert.equal(formatBytes(1536), "1.5 KB");
  assert.equal(formatBytes(5 * 1024 * 1024), "5.0 MB");
  assert.equal(formatBytes(150 * 1024 * 1024), "150 MB");
  assert.equal(formatBytes(3 * 1024 ** 3), "3.0 GB");
  assert.equal(formatBytes(-1), "—");
  assert.equal(formatBytes(Number.NaN), "—");
});

test("formatSpeed and formatEta", () => {
  assert.equal(formatSpeed(0), "—");
  assert.equal(formatSpeed(2 * 1024 * 1024), "2.0 MB/s");
  assert.equal(formatEta(null), "—");
  assert.equal(formatEta(0), "under a second");
  assert.equal(formatEta(45), "45s left");
  assert.equal(formatEta(125), "2m 5s left");
  assert.equal(formatEta(3 * 3600 + 20 * 60), "3h 20m left");
});

test("percent clamps and handles zero totals", () => {
  assert.equal(percent(50, 200), 25);
  assert.equal(percent(5, 0), 0);
  assert.equal(percent(300, 200), 100);
  assert.equal(percent(-5, 200), 0);
});

test("timeAgo", () => {
  assert.equal(timeAgo(1000, 1005), "just now");
  assert.equal(timeAgo(1000, 1030), "30s ago");
  assert.equal(timeAgo(1000, 1000 + 180), "3m ago");
  assert.equal(timeAgo(1000, 1000 + 7200), "2h ago");
  assert.equal(timeAgo(1000, 1000 + 3 * 86400), "3d ago");
  assert.equal(timeAgo(2000, 1000), "just now"); // clock skew never goes negative
});

test("path helpers", () => {
  assert.equal(baseName("/home/me/report.pdf"), "report.pdf");
  assert.equal(baseName("C:\\Users\\me\\report.pdf"), "report.pdf");
  assert.equal(joinRel("", "a"), "a");
  assert.equal(joinRel("a/b", "c"), "a/b/c");
  assert.equal(parentRel("a/b/c"), "a/b");
  assert.equal(parentRel("a"), "");
  assert.equal(parentRel(""), "");
});

test("manual connection validation", () => {
  assert.equal(isValidPort("47600"), true);
  assert.equal(isValidPort("0"), false);
  assert.equal(isValidPort("65536"), false);
  assert.equal(isValidPort("12ab"), false);
  assert.equal(isValidPort(""), false);
  assert.equal(looksLikeIp("192.168.1.20"), true);
  assert.equal(looksLikeIp("192.168.1.256"), false);
  assert.equal(looksLikeIp("not an ip"), false);
  assert.equal(looksLikeIp("fd00::1"), true);
  assert.equal(looksLikeIp("example.com"), false);
});

test("pluralize", () => {
  assert.equal(pluralize(1, "file"), "1 file");
  assert.equal(pluralize(3, "file"), "3 files");
  assert.equal(pluralize(2, "device", "devices"), "2 devices");
});

test("drop target hit testing", () => {
  assert.deepEqual(toCssPoint({ x: 400, y: 200 }, 2), { x: 200, y: 100 });
  assert.deepEqual(toCssPoint({ x: 400, y: 200 }, 0), { x: 400, y: 200 });
  const rect = { left: 10, top: 10, right: 110, bottom: 60 };
  assert.equal(pointInRect({ x: 50, y: 30 }, rect), true);
  assert.equal(pointInRect({ x: 5, y: 30 }, rect), false);
  const targets = [
    { id: "a", rect },
    { id: "b", rect: { left: 200, top: 10, right: 300, bottom: 60 } },
  ];
  assert.equal(targetAt({ x: 250, y: 20 }, targets), "b");
  assert.equal(targetAt({ x: 150, y: 20 }, targets), null);
});

test("store notifies only on real changes", () => {
  const store = createStore({ n: 1, label: "a" });
  let calls = 0;
  const off = store.subscribe(() => (calls += 1));
  store.set({ n: 1 });
  assert.equal(calls, 0);
  store.set({ n: 2 });
  assert.equal(calls, 1);
  store.set((prev) => ({ n: prev.n + 1 }));
  assert.equal(store.get().n, 3);
  assert.equal(calls, 2);
  off();
  store.set({ label: "b" });
  assert.equal(calls, 2, "unsubscribed listeners are not called");
});
