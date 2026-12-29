import { describe, expect, it } from "vitest";
import type { ProjectOverview, RunUpdate, RunningProcessItem } from "./api";
import { buildPhaseProgressModel, getActivePhaseName } from "./progress_view";

const baseOverview: ProjectOverview = {
  project: "C:\\w\\app",
  stage: "running",
  stage_label: "実行中",
  completed: 1,
  total: 3,
  phases: [
    { name: "01_init", status: "completed" },
    { name: "02_cache", status: "pending" },
    { name: "03_done", status: "pending" },
  ],
};

function makeLocalRun(running: boolean, over: Partial<RunUpdate["progress"]> = {}): RunUpdate {
  return {
    project: "C:\\w\\app",
    running,
    progress: {
      phases: [
        ["01_init", "completed"],
        ["02_cache", running ? "implementing" : "failed"],
        ["03_done", "pending"],
      ],
      phase: "02_cache",
      phase_index: 2,
      phase_total: 3,
      step: "implement",
      agent: "codex",
      elapsed_ms: 15_000,
      last_heartbeat: null,
      logs: [],
      result: running ? null : "failed",
      error: null,
      ...over,
    },
  };
}

function makePsRun(over: Partial<RunningProcessItem> = {}): RunningProcessItem {
  return {
    project: "C:\\w\\app",
    command: "run",
    progress: "2/3 02_cache (review)",
    started_at: "2026-12-29T10:00:00Z",
    elapsed_ms: 20_000,
    canceling: false,
    phase: "02_cache",
    phase_index: 2,
    phase_total: 3,
    step: "review",
    agent: "claude",
    ...over,
  };
}

describe("buildPhaseProgressModel", () => {
  it("builds phase list with step and agent for a running local run, preferring it over psRun", () => {
    const model = buildPhaseProgressModel(baseOverview, makeLocalRun(true), makePsRun(), null);
    expect(model.completed).toBe(1);
    expect(model.total).toBe(3);
    expect(model.percent).toBe(33);
    expect(model.phases).toEqual([
      { name: "01_init", status: "completed", statusLabel: "完了", stepLabel: null, agentLabel: null },
      { name: "02_cache", status: "running", statusLabel: "実行中", stepLabel: "実装", agentLabel: "Codex" },
      { name: "03_done", status: "pending", statusLabel: "未着手", stepLabel: null, agentLabel: null },
    ]);
  });

  it("uses terminal psRun when no local run is active and hides agent on gate steps", () => {
    const model = buildPhaseProgressModel(
      baseOverview,
      undefined,
      makePsRun({ step: "implement_gate", agent: "codex" }),
      null,
    );
    expect(model.phases[1]).toEqual({
      name: "02_cache",
      status: "running",
      statusLabel: "実行中",
      stepLabel: "検査",
      agentLabel: null,
    });
  });

  it("marks failed phase from a finished local run when overview is not done", () => {
    const model = buildPhaseProgressModel(baseOverview, makeLocalRun(false), undefined, null);
    expect(model.phases[1]).toMatchObject({
      name: "02_cache",
      status: "failed",
      statusLabel: "失敗",
      stepLabel: null,
      agentLabel: null,
    });
  });

  it("returns active phase name from local run or terminal psRun", () => {
    expect(getActivePhaseName(makeLocalRun(true), makePsRun({ phase: "other" }))).toBe("02_cache");
    expect(getActivePhaseName(undefined, makePsRun({ phase: "03_done" }))).toBe("03_done");
    expect(getActivePhaseName(undefined, makePsRun({ command: "feature", phase: "03_done" }))).toBeNull();
  });
});

describe("latest completed phase", () => {
  const withPhases = (phases: ProjectOverview["phases"]): ProjectOverview => ({
    ...baseOverview,
    phases,
  });

  it("picks the newest completion time, not the last in order", () => {
    const model = buildPhaseProgressModel(
      withPhases([
        { name: "01", status: "completed", at: "2026-12-29T14:35:31Z" },
        { name: "02", status: "completed", at: "2026-12-28T10:00:00Z" },
        { name: "03", status: "completed" },
        { name: "04", status: "pending" },
      ]),
      undefined,
      undefined,
      null,
    );
    expect(model.latest).toEqual({ name: "01", at: "2026-12-29T14:35:31Z" });
  });

  it("falls back to the last completed phase, and is null when none is completed", () => {
    const noTimes = withPhases([
      { name: "01", status: "completed" },
      { name: "02", status: "completed" },
      { name: "03", status: "pending" },
    ]);
    expect(buildPhaseProgressModel(noTimes, undefined, undefined, null).latest).toEqual({
      name: "02",
      at: null,
    });
    const none = withPhases([{ name: "01", status: "pending" }]);
    expect(buildPhaseProgressModel(none, undefined, undefined, null).latest).toBeNull();
  });

  it("prefers a phase that the current run has just finished", () => {
    const run = makeLocalRun(true, {
      phases: [
        ["01_init", "completed"],
        ["02_cache", "completed"],
        ["03_done", "implementing"],
      ],
      phase: "03_done",
    });
    const overview = withPhases([
      { name: "01_init", status: "completed", at: "2026-12-29T14:35:31Z" },
      { name: "02_cache", status: "pending" },
      { name: "03_done", status: "pending" },
    ]);
    expect(buildPhaseProgressModel(overview, run, undefined, null).latest).toEqual({
      name: "02_cache",
      at: null,
    });
  });
});
