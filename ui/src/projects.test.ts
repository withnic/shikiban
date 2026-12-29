import { afterEach, describe, expect, it, vi } from "vitest";
import type { ProjectListItem, RunUpdate, RunningProcessItem } from "./api";
import type { ProjectOverviewState } from "./dashboard_poller";
import {
  agentDisplayName,
  buildProjectRows,
  findSelectedProject,
  formatProjectCounts,
  isSameProjectListResponse,
  normalizePathKey,
  renderProjectList,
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
      kind: "single",
      path: "C:\\Users\\me\\projects\\Alpha",
      name: "Alpha",
      registered: true,
      missing: false,
      isSelected: true,
      isRunning: false,
      isBase: false,
      badgeText: null,
      badgeKind: null,
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
      canRemove: true,
    });

    expect(rows[1]).toEqual({
      kind: "single",
      path: "C:\\Users\\me\\projects\\Gone",
      name: "Gone",
      registered: true,
      missing: true,
      isSelected: false,
      isRunning: false,
      isBase: false,
      badgeText: "見つからない",
      badgeKind: "missing",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
      canRemove: true,
    });

    expect(rows[2]).toEqual({
      kind: "single",
      path: "C:\\Users\\me\\projects\\Discovered",
      name: "Discovered",
      registered: false,
      missing: false,
      isSelected: false,
      isRunning: false,
      isBase: false,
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
    const singleByName = (name: string) =>
      rows.find((r) => r.kind === "single" && r.name === name);
    expect(singleByName("run")).toMatchObject({
      badgeText: "実行中",
      badgeKind: "running",
      phaseLine: "フェーズ 2/5 02_cache",
      detailLine: "実装 · Codex · 1分20秒",
    });
    expect(singleByName("gate")).toMatchObject({
      badgeText: "実行中",
      phaseLine: "フェーズ 2/5 02_cache",
      detailLine: "検査 · 12秒",
    });
    expect(singleByName("feat")).toMatchObject({
      badgeText: "仕様作成中",
      badgeKind: "running",
      detailLine: "Claude · 30秒",
    });
    expect(singleByName("spec")).toMatchObject({
      badgeText: "仕様レビュー中",
      badgeKind: "running",
      detailLine: "Antigravity · 45秒",
    });
    expect(singleByName("wait")).toMatchObject({
      badgeText: "回答待ち",
      badgeKind: "waiting",
      detailLine: "Claude · 1分0秒",
    });
    expect(singleByName("unk")).toMatchObject({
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
    expect(rows.map((r) => (r.kind === "single" ? r.name : r.groupName))).toEqual([
      "active",
      "blocked",
      "done",
      "loading",
      "err",
    ]);
    expect(rows[1]).toMatchObject({ badgeText: "停止", badgeKind: "blocked", phaseLine: "1/3" });
    expect(rows[2]).toMatchObject({ badgeText: "完了", badgeKind: "done", phaseLine: "4/4" });
    expect(rows[3]).toMatchObject({ badgeText: "確認中", badgeKind: "loading" });
    expect(rows[4]).toMatchObject({
      badgeText: "状態を取得できません",
      badgeKind: "error",
      badgeTitle: "reifu timeout",
    });
    expect(formatProjectCounts(rows)).toBe("実行中 1 / プロジェクト 5");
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
    expect(formatProjectCounts(rows)).toBe("実行中 1 / プロジェクト 1");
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

interface MockTreeEl {
  tag: string;
  className: string;
  textContent: string;
  type: string;
  title: string;
  scrollTop: number;
  attrs: Record<string, string>;
  children: MockTreeEl[];
  parent: MockTreeEl | null;
  listeners: Map<string, Array<(ev: Event) => void>>;
  appendChild(child: MockTreeEl): MockTreeEl;
  replaceChildren(...nodes: MockTreeEl[]): void;
  setAttribute(name: string, value: string): void;
  getAttribute(name: string): string | null;
  addEventListener(name: string, fn: (ev: Event) => void): void;
  dispatch(name: string, ev?: Partial<KeyboardEvent> & { stopPropagation?: () => void; preventDefault?: () => void }): void;
  contains(target: unknown): boolean;
  focus(options?: { preventScroll?: boolean }): void;
  focusCalls: Array<{ preventScroll?: boolean } | undefined>;
}

function createTreeDom() {
  const docState: { activeElement: MockTreeEl | null } = { activeElement: null };

  const makeEl = (tag: string): MockTreeEl => {
    const el: MockTreeEl = {
      tag: tag.toLowerCase(),
      className: "",
      textContent: "",
      type: "",
      title: "",
      scrollTop: 0,
      attrs: {},
      children: [],
      parent: null,
      listeners: new Map(),
      focusCalls: [],
      appendChild(child: MockTreeEl) {
        child.parent = el;
        el.children.push(child);
        return child;
      },
      replaceChildren(...nodes: MockTreeEl[]) {
        for (const c of el.children) c.parent = null;
        el.children = [];
        for (const n of nodes) {
          n.parent = el;
          el.children.push(n);
        }
      },
      setAttribute(name: string, value: string) {
        el.attrs[name] = value;
      },
      getAttribute(name: string) {
        return el.attrs[name] ?? null;
      },
      addEventListener(name: string, fn: (ev: Event) => void) {
        const list = el.listeners.get(name) ?? [];
        list.push(fn);
        el.listeners.set(name, list);
      },
      dispatch(name, ev = {}) {
        const event = {
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
          ...ev,
        } as unknown as Event;
        for (const fn of el.listeners.get(name) ?? []) {
          fn(event);
        }
      },
      contains(target: unknown) {
        if (target === el) return true;
        return el.children.some((c) => c.contains(target));
      },
      focus(options) {
        el.focusCalls.push(options);
        docState.activeElement = el;
      },
    };
    return el;
  };

  const documentStub = {
    createElement: (tag: string) => makeEl(tag),
    get activeElement() {
      return docState.activeElement;
    },
  };

  vi.stubGlobal("document", documentStub);

  const findAll = (root: MockTreeEl, predicate: (el: MockTreeEl) => boolean): MockTreeEl[] => {
    const out: MockTreeEl[] = [];
    const walk = (node: MockTreeEl) => {
      if (predicate(node)) out.push(node);
      for (const child of node.children) walk(child);
    };
    walk(root);
    return out;
  };

  return { makeEl, docState, findAll };
}

describe("worktree tree grouping, sorting, diff badges, and rendering", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("mixes single-member groups, multi-member groups, and non-grouped projects with sorting and summaries", () => {
    const projects: ProjectListItem[] = [
      {
        path: "C:\\w\\plain",
        name: "plain",
        preset: "minimal",
        registered: true,
        missing: false,
        last_opened_at: null,
        group_key: null,
        group_name: null,
        branch: null,
        is_base: false,
      },
      {
        path: "C:\\w\\solo\\main",
        name: "solo / main",
        preset: "go-cli",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\solo\\.bare",
        group_name: "solo",
        branch: "main",
        is_base: true,
      },
      {
        path: "C:\\w\\hub\\zeta",
        name: "hub / zeta",
        preset: "rust-cli",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "feat/zeta",
        is_base: false,
      },
      {
        path: "C:\\w\\hub\\detached-dir",
        name: "hub / detached-dir",
        preset: "rust-cli",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: null,
        is_base: false,
      },
      {
        path: "C:\\w\\hub\\alpha",
        name: "hub / alpha",
        preset: "rust-cli",
        registered: true,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "feat/alpha",
        is_base: false,
      },
      {
        path: "C:\\w\\hub\\main",
        name: "hub / main",
        preset: "rust-cli",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "main",
        is_base: true,
      },
      {
        path: "C:\\w\\blocked-proj",
        name: "blocked-proj",
        registered: true,
        missing: false,
        last_opened_at: null,
      },
    ];

    const psRuns = new Map<string, RunningProcessItem>([
      [normalizePathKey("C:\\w\\hub\\zeta"), makePsRun("C:\\w\\hub\\zeta")],
    ]);
    const overviews = new Map<string, ProjectOverviewState>([
      [
        normalizePathKey("C:\\w\\hub\\alpha"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\hub\\alpha",
            stage: "blocked",
            stage_label: "停止",
            completed: 1,
            total: 3,
            phases: [],
            worktree: { base_branch: "main", ahead: 1, behind: 2, dirty: false },
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\blocked-proj"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\blocked-proj",
            stage: "blocked",
            stage_label: "停止",
            completed: 0,
            total: 2,
            phases: [],
          },
        },
      ],
    ]);

    const entries = buildProjectRows(projects, "C:\\w\\hub\\alpha", { psRuns, overviews });
    // Top-level sort: hub (has running child: prio 0) -> blocked-proj (prio 1) -> plain -> solo
    expect(entries.map((e) => (e.kind === "group" ? `group:${e.groupName}` : `single:${e.name}`))).toEqual([
      "group:hub",
      "single:blocked-proj",
      "single:plain",
      "single:solo / main",
    ]);

    const group = entries[0]!;
    expect(group.kind).toBe("group");
    if (group.kind !== "group") return;
    expect(group.groupName).toBe("hub");
    expect(group.preset).toBe("rust-cli");
    expect(group.summaryLine).toBe("実行中 1 · 停止 1 · 作業中のブランチ 3");
    expect(group.isExpanded).toBe(true);
    expect(group.hasSelectedChild).toBe(true);
    expect(group.isSelected).toBe(false);
    expect(group.canRemove).toBe(true);
    expect(group.removePath).toBe("C:\\w\\hub\\alpha");
    expect(group.memberPaths).toHaveLength(4);
    // Child sort: base -> running -> blocked -> others (folder basename for null branch)
    expect(group.children.map((c) => c.name)).toEqual([
      "main",
      "feat/zeta",
      "feat/alpha",
      "detached-dir",
    ]);
    expect(group.children[0]?.isBase).toBe(true);
    expect(group.children[2]?.phaseLine).toBe("1/3 · 基準より 2 件遅れ");

    expect(formatProjectCounts(entries)).toBe("実行中 1 / プロジェクト 4");
  });

  it("shows merge-ready, no-diff, and behind labels according to spec 023 §3.5", () => {
    const projects: ProjectListItem[] = [
      { path: "C:\\w\\merge", name: "merge", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\clean", name: "clean", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\dirty", name: "dirty", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\ready", name: "ready", registered: true, missing: false, last_opened_at: null },
      { path: "C:\\w\\empty-total", name: "empty-total", registered: true, missing: false, last_opened_at: null },
    ];

    const overviews = new Map<string, ProjectOverviewState>([
      [
        normalizePathKey("C:\\w\\merge"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\merge",
            stage: "done",
            stage_label: "完了",
            completed: 3,
            total: 3,
            phases: [],
            worktree: { base_branch: "main", ahead: 2, behind: 0, dirty: false },
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\clean"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\clean",
            stage: "done",
            stage_label: "完了",
            completed: 2,
            total: 2,
            phases: [],
            worktree: { base_branch: "main", ahead: 0, behind: 1, dirty: false },
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\dirty"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\dirty",
            stage: "done",
            stage_label: "完了",
            completed: 2,
            total: 2,
            phases: [],
            worktree: { base_branch: "main", ahead: 1, behind: 0, dirty: true },
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\ready"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\ready",
            stage: "ready",
            stage_label: "実装待ち",
            completed: 1,
            total: 4,
            phases: [],
            worktree: { base_branch: "main", ahead: 3, behind: 4, dirty: false },
          },
        },
      ],
      [
        normalizePathKey("C:\\w\\empty-total"),
        {
          status: "ready",
          overview: {
            project: "C:\\w\\empty-total",
            stage: "done",
            stage_label: "完了",
            completed: 0,
            total: 0,
            phases: [],
            worktree: { base_branch: "main", ahead: 0, behind: 3, dirty: false },
          },
        },
      ],
    ]);

    const entries = buildProjectRows(projects, null, { overviews });
    const byName = (name: string) => entries.find((e) => e.kind === "single" && e.name === name);
    expect(byName("merge")).toMatchObject({
      badgeText: "マージ待ち",
      badgeKind: "merge-ready",
      phaseLine: "3/3",
    });
    expect(byName("clean")).toMatchObject({
      badgeText: "基準と差なし",
      badgeKind: "done",
      phaseLine: "2/2 · 基準より 1 件遅れ",
    });
    expect(byName("dirty")).toMatchObject({
      badgeText: "完了",
      badgeKind: "done",
    });
    expect(byName("ready")).toMatchObject({
      badgeText: "実装待ち",
      badgeKind: "stage",
      phaseLine: "1/4 · 基準より 4 件遅れ",
    });
    expect(byName("empty-total")).toMatchObject({
      badgeText: "基準と差なし",
      badgeKind: "done",
      phaseLine: "基準より 3 件遅れ",
    });
  });

  it("marks the worktree with the newest commit once every member is checked", () => {
    const member = (name: string): ProjectListItem => ({
      path: `C:\\hub\\${name}`,
      name,
      registered: name === "main",
      missing: false,
      last_opened_at: null,
      group_key: "c:\\hub\\.bare",
      group_name: "hub",
      branch: name,
      is_base: name === "main",
    });
    const ready = (name: string, last_commit_at: number | null): [string, ProjectOverviewState] =>
      [
        normalizePathKey(`C:\\hub\\${name}`),
        {
          status: "ready" as const,
          overview: {
            project: `C:\\hub\\${name}`,
            stage: "done" as const,
            stage_label: "完了",
            completed: 1,
            total: 1,
            phases: [],
            last_commit_at,
          },
        },
      ];
    const projects = [member("main"), member("feat-a"), member("feat-b")];
    const latest = (overviews: Parameters<typeof buildProjectRows>[2]) => {
      const group = buildProjectRows(projects, null, overviews)[0]!;
      if (group.kind !== "group") throw new Error("expected a group");
      return group.children.filter((c) => c.isLatest).map((c) => c.name);
    };

    const main = ready("main", 1_000_000);
    const a = ready("feat-a", 3_000_000);
    expect(latest({ overviews: new Map([main, a, ready("feat-b", 2_000_000)]) })).toEqual([
      "feat-a",
    ]);
    expect(latest({ overviews: new Map([main, a, ready("feat-b", 3_000_000)]) })).toEqual([
      "feat-a",
      "feat-b",
    ]);
    // 基準と並んだら基準だけに付ける
    expect(
      latest({ overviews: new Map([ready("main", 3_000_000), a, ready("feat-b", 1_000_000)]) }),
    ).toEqual(["main"]);
    expect(latest({ overviews: new Map([main, a, ready("feat-b", null)]) })).toEqual(["feat-a"]);
    expect(latest({ overviews: new Map([main, a]) })).toEqual([]);
  });

  it("shows remove button on a group only when at least one member is registered", () => {
    const dom = createTreeDom();
    const listEl = dom.makeEl("ul");
    const onRemove = vi.fn();

    const makeGroupProjects = (registeredBase: boolean): ProjectListItem[] => [
      {
        path: "C:\\w\\hub\\main",
        name: "hub / main",
        registered: registeredBase,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "main",
        is_base: true,
      },
      {
        path: "C:\\w\\hub\\feat",
        name: "hub / feat",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "feat",
        is_base: false,
      },
    ];

    const workspaceOnly = buildProjectRows(makeGroupProjects(false), null);
    renderProjectList(listEl as unknown as HTMLElement, workspaceOnly, {
      onSelect: vi.fn(),
      onRemove,
    });
    expect(dom.findAll(listEl, (el) => el.textContent === "一覧から外す")).toHaveLength(0);

    const registered = buildProjectRows(makeGroupProjects(true), null);
    renderProjectList(listEl as unknown as HTMLElement, registered, {
      onSelect: vi.fn(),
      onRemove,
    });
    const removeButtons = dom.findAll(listEl, (el) => el.textContent === "一覧から外す");
    expect(removeButtons).toHaveLength(1);
    removeButtons[0]!.dispatch("click");
    expect(onRemove).toHaveBeenCalledWith("C:\\w\\hub\\main", [
      "C:\\w\\hub\\main",
      "C:\\w\\hub\\feat",
    ]);
  });

  it("marks collapsed group header as selected when it contains the selected child and preserves focus, scroll, and collapse state on rerender", () => {
    const dom = createTreeDom();
    const listEl = dom.makeEl("ul");
    const onToggleGroup = vi.fn();

    const projects: ProjectListItem[] = [
      {
        path: "C:\\w\\hub\\main",
        name: "hub / main",
        registered: true,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "main",
        is_base: true,
      },
      {
        path: "C:\\w\\hub\\feat",
        name: "hub / feat",
        registered: false,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "feat",
        is_base: false,
      },
    ];

    const collapsedGroups = new Set<string>([normalizePathKey("C:\\w\\hub\\.bare")]);
    const collapsedEntries = buildProjectRows(projects, "C:\\w\\hub\\feat", {
      collapsedGroups,
    });
    renderProjectList(listEl as unknown as HTMLElement, collapsedEntries, {
      onSelect: vi.fn(),
      onRemove: vi.fn(),
      onToggleGroup,
    });

    const groupLi = dom.findAll(listEl, (el) => el.className === "project-group")[0]!;
    expect(groupLi.getAttribute("aria-expanded")).toBe("false");
    expect(groupLi.getAttribute("aria-selected")).toBe("true");
    const header = dom.findAll(listEl, (el) => el.className.includes("project-group-header"))[0]!;
    expect(header.className).toContain("selected");
    expect(dom.findAll(listEl, (el) => el.className.includes("project-child-item"))).toHaveLength(0);

    // Focus the group toggle button and set scrollTop, then simulate a polling rerender.
    const toggleBtn = dom.findAll(listEl, (el) => el.className === "project-group-toggle")[0]!;
    toggleBtn.focus();
    listEl.scrollTop = 142;

    const refreshedEntries = buildProjectRows(projects, "C:\\w\\hub\\feat", {
      collapsedGroups,
      psRuns: new Map([[normalizePathKey("C:\\w\\hub\\feat"), makePsRun("C:\\w\\hub\\feat")]]),
    });
    renderProjectList(listEl as unknown as HTMLElement, refreshedEntries, {
      onSelect: vi.fn(),
      onRemove: vi.fn(),
      onToggleGroup,
    });

    expect(listEl.scrollTop).toBe(142);
    const groupLiAfter = dom.findAll(listEl, (el) => el.className === "project-group")[0]!;
    expect(groupLiAfter.getAttribute("aria-expanded")).toBe("false");
    const toggleBtnAfter = dom.findAll(listEl, (el) => el.className === "project-group-toggle")[0]!;
    expect(dom.docState.activeElement).toBe(toggleBtnAfter);
    expect(toggleBtnAfter.focusCalls).toEqual([{ preventScroll: true }]);

    // Now test expanded state keyboard navigation (ArrowRight, ArrowDown, ArrowLeft, ArrowUp, Home, End).
    collapsedGroups.clear();
    const expandedEntries = buildProjectRows(projects, "C:\\w\\hub\\feat", {
      collapsedGroups,
    });
    renderProjectList(listEl as unknown as HTMLElement, expandedEntries, {
      onSelect: vi.fn(),
      onRemove: vi.fn(),
      onToggleGroup,
    });
    const expToggle = dom.findAll(listEl, (el) => el.className === "project-group-toggle")[0]!;
    const childBtns = dom.findAll(listEl, (el) => el.className === "project-item-main");
    expect(childBtns).toHaveLength(2);
    expect(dom.findAll(listEl, (el) => el.className === "badge badge-base")[0]?.textContent).toBe("基準");

    expToggle.focus();
    expToggle.dispatch("keydown", { key: "ArrowRight" });
    expect(dom.docState.activeElement).toBe(childBtns[0]);
    childBtns[0]!.dispatch("keydown", { key: "ArrowDown" });
    expect(dom.docState.activeElement).toBe(childBtns[1]);
    childBtns[1]!.dispatch("keydown", { key: "Home" });
    expect(dom.docState.activeElement).toBe(expToggle);
    expToggle.dispatch("keydown", { key: "End" });
    expect(dom.docState.activeElement).toBe(childBtns[1]);
    childBtns[1]!.dispatch("keydown", { key: "ArrowLeft" });
    expect(dom.docState.activeElement).toBe(expToggle);
    expToggle.dispatch("keydown", { key: "ArrowLeft" });
    expect(onToggleGroup).toHaveBeenCalledWith(normalizePathKey("C:\\w\\hub\\.bare"));
  });

  it("compares ProjectListResponse equality accurately", () => {
    const base: ProjectListItem[] = [
      {
        path: "C:\\w\\hub\\main",
        name: "hub / main",
        preset: "rust-cli",
        registered: true,
        missing: false,
        last_opened_at: null,
        group_key: "C:\\w\\hub\\.bare",
        group_name: "hub",
        branch: "main",
        is_base: true,
      },
    ];
    expect(
      isSameProjectListResponse(base, "C:\\w\\hub\\main", {
        projects: [{ ...base[0]! }],
        selected: "C:\\w\\hub\\main",
      }),
    ).toBe(true);
    expect(
      isSameProjectListResponse(base, "C:\\w\\hub\\main", {
        projects: [{ ...base[0]! }],
        selected: null,
      }),
    ).toBe(false);
    expect(
      isSameProjectListResponse(base, "C:\\w\\hub\\main", {
        projects: [{ ...base[0]!, branch: "develop" }],
        selected: "C:\\w\\hub\\main",
      }),
    ).toBe(false);
  });
});
