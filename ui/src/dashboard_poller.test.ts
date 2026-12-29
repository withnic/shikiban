import { describe, expect, it, vi } from "vitest";
import type { ProjectListItem, ProjectOverview, RunningProcessItem } from "./api";
import {
  DashboardPoller,
  MAX_CONCURRENT_OVERVIEWS,
  OVERVIEW_FOCUS_COOLDOWN_MS,
  RUNNING_POLL_INTERVAL_MS,
  type PollerClock,
} from "./dashboard_poller";
import { normalizePathKey } from "./projects";

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createFakeClock(initialNow = 1_000) {
  let nowMs = initialNow;
  let nextId = 1;
  const intervals = new Map<number, { fn: () => void; ms: number }>();

  const clock: PollerClock = {
    now: () => nowMs,
    setInterval: (fn, ms) => {
      const id = nextId++;
      intervals.set(id, { fn, ms });
      return id;
    },
    clearInterval: (handle) => {
      intervals.delete(handle as number);
    },
  };

  return {
    clock,
    advance(ms: number) {
      nowMs += ms;
    },
    tickIntervals() {
      for (const entry of Array.from(intervals.values())) {
        entry.fn();
      }
    },
    activeIntervalCount() {
      return intervals.size;
    },
  };
}

function makeProject(name: string): ProjectListItem {
  return {
    path: `C:\\work\\${name}`,
    name,
    registered: true,
    missing: false,
    last_opened_at: null,
  };
}

function makeOverview(project: string, completed = 1, total = 3): ProjectOverview {
  return {
    project,
    stage: "ready",
    stage_label: "実装待ち",
    completed,
    total,
    phases: [],
  };
}

function makeRunning(project: string): RunningProcessItem {
  return {
    project,
    command: "run",
    progress: "1/3 01_init (implement)",
    started_at: "2026-12-29T10:00:00Z",
    elapsed_ms: 5_000,
    canceling: false,
    phase: "01_init",
    phase_index: 1,
    phase_total: 3,
    step: "implement",
    agent: "codex",
  };
}

async function flushMicrotasks(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await Promise.resolve();
  }
}

describe("DashboardPoller", () => {
  it("limits concurrent overview fetches to 4 and continues after one fails", async () => {
    const fakeClock = createFakeClock();
    const pending = new Map<string, Deferred<ProjectOverview>>();
    let active = 0;
    let maxActive = 0;

    const poller = new DashboardPoller({
      clock: fakeClock.clock,
      normalizeKey: normalizePathKey,
      formatError: (err) => String(err),
      onChange: vi.fn(),
      fetchRunning: async () => [],
      fetchOverview: (project) => {
        active++;
        maxActive = Math.max(maxActive, active);
        const d = createDeferred<ProjectOverview>();
        pending.set(project, d);
        return d.promise.finally(() => {
          active--;
        });
      },
    });

    const projects = Array.from({ length: 8 }, (_, i) => makeProject(`p${i + 1}`));
    poller.setProjects(projects);

    expect(pending.size).toBe(MAX_CONCURRENT_OVERVIEWS);
    expect(maxActive).toBe(4);

    // Fail p1 — queue must continue and start p5.
    pending.get(projects[0]!.path)!.reject("network down");
    await flushMicrotasks();

    expect(poller.getOverviews().get(normalizePathKey(projects[0]!.path))).toEqual({
      status: "error",
      overview: null,
      error: "network down",
    });
    expect(pending.size).toBe(5);
    expect(maxActive).toBe(4);

    // Complete remaining items in waves.
    for (let i = 1; i < projects.length; i++) {
      const p = projects[i]!.path;
      pending.get(p)!.resolve(makeOverview(p, i, 8));
      await flushMicrotasks();
    }

    expect(maxActive).toBe(4);
    expect(poller.getOverviews().get(normalizePathKey(projects[7]!.path))).toEqual({
      status: "ready",
      overview: makeOverview(projects[7]!.path, 7, 8),
    });
  });

  it("polls list_running every 3s only when visible and never overlaps calls", async () => {
    const fakeClock = createFakeClock();
    const calls: Deferred<RunningProcessItem[]>[] = [];

    const poller = new DashboardPoller({
      clock: fakeClock.clock,
      normalizeKey: normalizePathKey,
      formatError: (err) => String(err),
      onChange: vi.fn(),
      fetchOverview: async (project) => makeOverview(project),
      fetchRunning: () => {
        const d = createDeferred<RunningProcessItem[]>();
        calls.push(d);
        return d.promise;
      },
    });

    expect(fakeClock.activeIntervalCount()).toBe(0);
    poller.setVisible(true);
    expect(fakeClock.activeIntervalCount()).toBe(1);
    expect(calls).toHaveLength(1);

    // Still in-flight — ticking must not overlap.
    fakeClock.advance(RUNNING_POLL_INTERVAL_MS);
    fakeClock.tickIntervals();
    expect(calls).toHaveLength(1);

    // Resolve first call, next tick fires second call.
    calls[0]!.resolve([]);
    await flushMicrotasks();
    fakeClock.tickIntervals();
    expect(calls).toHaveLength(2);

    // Hiding stops polling.
    poller.setVisible(false);
    expect(fakeClock.activeIntervalCount()).toBe(0);
    calls[1]!.resolve([]);
    await flushMicrotasks();
    fakeClock.tickIntervals();
    expect(calls).toHaveLength(2);
  });

  it("retains previous running snapshot when list_running fails", async () => {
    const fakeClock = createFakeClock();
    const p1 = makeProject("alpha");
    let shouldFail = false;

    const poller = new DashboardPoller({
      clock: fakeClock.clock,
      normalizeKey: normalizePathKey,
      formatError: (err) => String(err),
      onChange: vi.fn(),
      fetchOverview: async (project) => makeOverview(project),
      fetchRunning: async () => {
        if (shouldFail) throw new Error("ps failed");
        return [makeRunning(p1.path)];
      },
    });

    poller.setProjects([p1]);
    await poller.pollRunning();
    expect(poller.getRunning().has(normalizePathKey(p1.path))).toBe(true);

    shouldFail = true;
    await poller.pollRunning();
    expect(poller.getRunning().has(normalizePathKey(p1.path))).toBe(true);
    expect(poller.getRunning().get(normalizePathKey(p1.path))?.phase).toBe("01_init");
  });

  it("refetches project overview when a ps run disappears or onRunFinished is called", async () => {
    const fakeClock = createFakeClock();
    const p1 = makeProject("alpha");
    let runningItems: RunningProcessItem[] = [makeRunning(p1.path)];
    const overviewCalls: string[] = [];

    const poller = new DashboardPoller({
      clock: fakeClock.clock,
      normalizeKey: normalizePathKey,
      formatError: (err) => String(err),
      onChange: vi.fn(),
      fetchRunning: async () => runningItems,
      fetchOverview: async (project) => {
        overviewCalls.push(project);
        return makeOverview(project, overviewCalls.length, 3);
      },
    });

    poller.setProjects([p1]);
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(1);

    await poller.pollRunning();
    expect(overviewCalls).toHaveLength(1);

    // Run disappears from ps -> triggers overview refresh for alpha.
    runningItems = [];
    await poller.pollRunning();
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(2);

    // Explicit onRunFinished also refreshes overview and polls running.
    poller.onRunFinished(p1.path);
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(3);
  });

  it("enforces the 30s cooldown on window focus for overview refreshes", async () => {
    const fakeClock = createFakeClock(10_000);
    const p1 = makeProject("alpha");
    const overviewCalls: string[] = [];

    const poller = new DashboardPoller({
      clock: fakeClock.clock,
      normalizeKey: normalizePathKey,
      formatError: (err) => String(err),
      onChange: vi.fn(),
      fetchRunning: async () => [],
      fetchOverview: async (project) => {
        overviewCalls.push(project);
        return makeOverview(project);
      },
    });

    poller.setProjects([p1]);
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(1);

    fakeClock.advance(OVERVIEW_FOCUS_COOLDOWN_MS - 1_000);
    poller.onWindowFocus();
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(1);

    fakeClock.advance(1_000);
    poller.onWindowFocus();
    await flushMicrotasks();
    expect(overviewCalls).toHaveLength(2);
  });
});

describe("変化がないときの描画", () => {
  it("実行中の一覧が同じなら onChange を呼ばない", async () => {
    const onChange = vi.fn();
    const poller = new DashboardPoller({
      fetchOverview: vi.fn(),
      fetchRunning: vi.fn().mockResolvedValue([]),
      normalizeKey: (p) => p,
      formatError: String,
      onChange,
    });
    await poller.pollRunning();
    await poller.pollRunning();
    expect(onChange).not.toHaveBeenCalled();
  });
});
