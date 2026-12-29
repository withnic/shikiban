import { describe, expect, it } from "vitest";
import type { ProjectListItem, RunUpdate, RunningProcessItem } from "./api";
import type { ProjectOverviewState } from "./dashboard_poller";
import {
  agentDisplayName,
  buildProjectRows,
  findSelectedProject,
  formatProjectCounts,
  normalizePathKey,
} from "./projects";

function makeRunUpdate(project: string, running: boolean, overrides: Partial<RunUpdate["progress"]> = {}): RunUpdate {
  return {
    project,
    running,
    progress: {
      phases: [],
      phase: "02_cache",
      phase_index: 2,
      phase_total: 5,
      step: "implement",
      agent: "codex",
      elapsed_ms: 80_000,
      last_heartbeat: null,
      logs: [],
      result: null,
      error: null,
      ...overrides,
    },
  };
}

function makePsRun(project: string, overrides: Partial<RunningProcessItem> = {}): RunningProcessItem {
  return {
    project,
    command: "run",
    progress: "2/5 02_cache (implement)",
    started_at: "2026-12-29T10:00:00Z",
    elapsed_ms: 80_000,
    canceling: false,
    phase: "02_cache",
    phase_index: 2,
    phase_total: 5,
    step: "implement",
    agent: "codex",
    ...overrides,
  };
}

describe("projects view model", () => {
  const sampleProjects: ProjectListItem[] = [
    {
      path: "C:\\Users\\me\\projects\\Alpha",
      name: "Alpha",
      registered: true,
      missing: false,
      last_opened_at: "2026-11-28T08:00:00Z",
    },
    {
      path: "C:\\Users\\me\\projects\\Gone",
      name: "Gone",
      registered: true,
      missing: true,
      last_opened_at: "2026-11-28T07:00:00Z",
    },
    {
      path: "C:\\Users\\me\\projects\\Discovered",
      name: "Discovered",
      registered: false,
      missing: false,
      last_opened_at: null,
    },
  ];

  it("builds row view models with selection, missing, workspace, and remove flags", () => {
    const rows = buildProjectRows(sampleProjects, "c:\\users\\me\\projects\\alpha\\");
    expect(rows).toHaveLength(3);

    expect(rows[0]).toEqual({
      path: "C:\\Users\\me\\projects\\Alpha",
      name: "Alpha",
      registered: true,
      missing: false,
      isSelected: true,
      isRunning: false,
      badgeText: null,
      badgeKind: null,
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
      canRemove: true,
    });

    expect(rows[1]).toEqual({
      path: "C:\\Users\\me\\projects\\Gone",
      name: "Gone",
      registered: true,
      missing: true,
      isSelected: false,
      isRunning: false,
      badgeText: "見つからない",
      badgeKind: "missing",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
      canRemove: true,
    });

    expect(rows[2]).toEqual({
      path: "C:\\Users\\me\\projects\\Discovered",
      name: "Discovered",
      registered: false,
      missing: false,
      isSelected: false,
      isRunning: false,
      badgeText: "ワークスペース",
      badgeKind: "workspace",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
      canRemove: false,
    });
  });

  it("maps agent display names", () => {
    expect(agentDisplayName("claude")).toBe("Claude");
    expect(agentDisplayName("codex")).toBe("Codex");
    expect(agentDisplayName("agy")).toBe("Antigravity");
    expect(agentDisplayName("antigravity")).toBe("Antigravity");
    expect(agentDisplayName("gemini")).toBe("Gemini");
    expect(agentDisplayName("custom-ai")).toBe("custom-ai");
    expect(agentDisplayName(null)).toBe("");
  });

  it("formats running, gate, feature, spec review, waiting_input, and unknown progress rows", () => {
    const projects: ProjectListItem[] = [
      { path: "C:\\w\\run", name: "run", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\gate", name: "gate", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\feat", name: "feat", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\spec", name: "spec", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\wait", name: "wait", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\unk", name: "unk", registered: true, missing: false, last_opened_at: null },
    ];
    const psRuns = new Map<string, RunningProcessItem>([
      [normalizePathKey("C:\\w\\run"), makePsRun("C:\\w\\run")],
      [
        normalizePathKey("C:\\w\\gate"),
        makePsRun("C:\\w\\gate", {
          progress: "2/5 02_cache (implement_gate)",
          step: "implement_gate",
          agent: "codex",
          elapsed_ms: 12_000,
        }),
      ],
      [
        normalizePathKey("C:\\w\\feat"),
        makePsRun("C:\\w\\feat", {
          command: "feature",
          progress: "",
          phase: null,
          phase_index: null,
          phase_total: null,
          step: null,
          agent: "claude",
          elapsed_ms: 30_000,
        }),
      ],
      [
        normalizePathKey("C:\\w\\spec"),
        makePsRun("C:\\w\\spec", {
          command: "spec review",
          progress: "",
          phase: null,
          phase_index: null,
          phase_total: null,
          step: null,
          agent: "agy",
          elapsed_ms: 45_000,
        }),
      ],
      [
        normalizePathKey("C:\\w\\wait"),
        makePsRun("C:\\w\\wait", {
          command: "feature",
          progress: "waiting_input",
          phase: null,
          phase_index: null,
          phase_total: null,
          step: "waiting_input",
          agent: "claude",
          elapsed_ms: 60_000,
        }),
      ],
      [
        normalizePathKey("C:\\w\\unk"),
        makePsRun("C:\\w\\unk", {
          progress: "preparing workspace",
          phase: null,
          phase_index: null,
          phase_total: null,
          step: null,
          agent: null,
          elapsed_ms: 5_000,
        }),
      ],
    ]);

    const rows = buildProjectRows(projects, null, { psRuns });
    expect(rows.find((r) => r.name === "run")).toMatchObject({
      badgeText: "実行中",
      badgeKind: "running",
      phaseLine: "フェーズ 2/5 02_cache",
      detailLine: "実装 · Codex · 1分20秒",
    });
    expect(rows.find((r) => r.name === "gate")).toMatchObject({
      badgeText: "実行中",
      phaseLine: "フェーズ 2/5 02_cache",
      detailLine: "検査 · 12秒",
    });
    expect(rows.find((r) => r.name === "feat")).toMatchObject({
      badgeText: "仕様作成中",
      badgeKind: "running",
      detailLine: "Claude · 30秒",
    });
    expect(rows.find((r) => r.name === "spec")).toMatchObject({
      badgeText: "仕様レビュー中",
      badgeKind: "running",
      detailLine: "Antigravity · 45秒",
    });
    expect(rows.find((r) => r.name === "wait")).toMatchObject({
      badgeText: "回答待ち",
      badgeKind: "waiting",
      detailLine: "Claude · 1分0秒",
    });
    expect(rows.find((r) => r.name === "unk")).toMatchObject({
      badgeText: "実行中",
      phaseLine: "preparing workspace",
      detailLine: "5秒",
    });
  });

  it("renders non-running stages, loading, and errors, and sorts running -> blocked -> others", () => {
    const projects: ProjectListItem[] = [
      { path: "C:\\w\\done", name: "done", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\loading", name: "loading", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\blocked", name: "blocked", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\err", name: "err", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\active", name: "active", registered: true, missing: false, last_opened_at: null },
    ];
    const overviews = new Map<string, ProjectOverviewState>([
      [
        normalizePathKey("C:\\w\\done"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\done",
            stage: "done",
            stage_label: "完了",
            completed: 4,
            total: 4,
            phases: [],
          },
        },
      ],
      [normalizePathKey("C:\\w\\loading"), { status: "loading", overview: null }],
      [
        normalizePathKey("C:\\w\\blocked"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\blocked",
            stage: "blocked",
            stage_label: "停止",
            completed: 1,
            total: 3,
            phases: [],
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\err"),
        { status: "error", overview: null, error: "reifu timeout" },
      ],
    ]);
    const psRuns = new Map<string, RunningProcessItem>([
      [normalizePathKey("C:\\w\\active"), makePsRun("C:\\w\\active")],
    ]);

    const rows = buildProjectRows(projects, null, { overviews, psRuns });
    expect(rows.map((r) => r.name)).toEqual(["active", "blocked", "done", "loading", "err"]);
    expect(rows[1]).toMatchObject({ badgeText: "停止", badgeKind: "blocked", phaseLine: "1/3" });
    expect(rows[2]).toMatchObject({ badgeText: "完了", badgeKind: "done", phaseLine: "4/4" });
    expect(rows[3]).toMatchObject({ badgeText: "確認中", badgeKind: "loading" });
    expect(rows[4]).toMatchObject({
      badgeText: "状態を取得できません",
      badgeKind: "error",
      badgeTitle: "reifu timeout",
    });
    expect(formatProjectCounts(rows)).toBe("実行中 1 / 全 5");
  });

  it("prefers localRuns over psRuns without duplicating the same project", () => {
    const proj: ProjectListItem = {
      path: "C:\\w\\dup",
      name: "dup",
      registered: true,
      missing: false,
      last_opened_at: null,
    };
    const key = normalizePathKey(proj.path);
    const localRuns = new Map<string, RunUpdate>([
      [
        key,
        makeRunUpdate(proj.path, true, {
          phase: "03_local",
          phase_index: 3,
          phase_total: 5,
          step: "review",
          agent: "claude",
          elapsed_ms: 15_000,
        }),
      ],
    ]);
    const psRuns = new Map<string, RunningProcessItem>([
      [
        key,
        makePsRun(proj.path, {
          phase: "02_stale",
          phase_index: 2,
          phase_total: 5,
          step: "implement",
          agent: "codex",
        }),
      ],
    ]);

    const rows = buildProjectRows([proj], null, { localRuns, psRuns });
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({
      isRunning: true,
      phaseLine: "フェーズ 3/5 03_local",
      detailLine: "レビュー · Claude · 15秒",
    });
    expect(formatProjectCounts(rows)).toBe("実行中 1 / 全 1");
  });

  it("finds selected project case-insensitively", () => {
    const found = findSelectedProject(sampleProjects, "c:/users/me/projects/gone");
    expect(found?.name).toBe("Gone");
    expect(findSelectedProject(sampleProjects, null)).toBeNull();
    expect(findSelectedProject(sampleProjects, "C:\\does\\not\\exist")).toBeNull();
  });

  it("normalizes path keys consistently", () => {
    expect(normalizePathKey("C:/Foo/Bar/")).toBe("c:\\foo\\bar");
    expect(normalizePathKey("C:\\")).toBe("c:\\");
  });
});
