import type {
  ProjectListItem,
  ProjectListResponse,
  RunUpdate,
  RunningProcessItem,
} from "./api";
import type { ProjectOverviewState } from "./dashboard_poller";

export type ProjectBadgeKind =
  | "running"
  | "waiting"
  | "blocked"
  | "done"
  | "merge-ready"
  | "stage"
  | "loading"
  | "error"
  | "missing"
  | "workspace";

export interface ProjectRowViewModel {
  path: string;
  name: string;
  preset?: string;
  registered: boolean;
  missing: boolean;
  isSelected: boolean;
  isRunning: boolean;
  isBase: boolean;
  badgeText: string | null;
  badgeKind: ProjectBadgeKind | null;
  badgeTitle: string | null;
  phaseLine: string | null;
  detailLine: string | null;
  sortPriority: number;
  canRemove: boolean;
  /** 同じグループの中で最後のコミットが最も新しい。 */
  isLatest?: boolean;
  lastCommitLine?: string;
}

export interface ProjectSingleEntry extends ProjectRowViewModel {
  kind: "single";
}

export interface ProjectGroupEntry {
  kind: "group";
  groupKey: string;
  groupName: string;
  preset?: string;
  summaryLine: string | null;
  isExpanded: boolean;
  isSelected: boolean;
  hasSelectedChild: boolean;
  sortPriority: number;
  canRemove: boolean;
  removePath: string;
  memberPaths: string[];
  children: ProjectRowViewModel[];
}

export type ProjectListEntry = ProjectSingleEntry | ProjectGroupEntry;

export interface ProjectListState {
  localRuns?: ReadonlyMap<string, RunUpdate>;
  psRuns?: ReadonlyMap<string, RunningProcessItem>;
  overviews?: ReadonlyMap<string, ProjectOverviewState>;
  collapsedGroups?: ReadonlySet<string>;
}

export function normalizePathKey(path: string): string {
  let normalized = path.replaceAll("/", "\\");
  while (normalized.length > 3 && normalized.endsWith("\\")) {
    normalized = normalized.slice(0, -1);
  }
  return normalized.toLowerCase();
}

export function agentDisplayName(agent: string | null | undefined): string {
  if (!agent) return "";
  switch (agent.toLowerCase()) {
    case "claude":
      return "Claude";
    case "codex":
      return "Codex";
    case "agy":
    case "antigravity":
      return "Antigravity";
    case "gemini":
      return "Gemini";
    default:
      return agent;
  }
}

export function formatElapsed(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  if (hours > 0) {
    return `${hours}時間${mins}分`;
  }
  if (mins > 0) {
    return `${mins}分${secs}秒`;
  }
  return `${secs}秒`;
}

export function formatStepLabel(step: string | null | undefined): string | null {
  if (!step) return null;
  if (step.endsWith("_gate")) return "検査";
  if (step.endsWith("_gate_fix")) return "検査の直し";
  switch (step) {
    case "implement":
      return "実装";
    case "review":
      return "レビュー";
    case "implement_commit":
    case "review_commit":
      return "コミット";
    case "waiting_input":
      return "回答待ち";
    default:
      return step;
  }
}

function isGateStep(step: string | null | undefined): boolean {
  return typeof step === "string" && step.endsWith("_gate");
}

function buildPhaseLineFromParts(
  phaseIndex: number | null,
  phaseTotal: number | null,
  phase: string | null,
  fallbackRaw = "",
): string | null {
  if (phaseTotal !== null && phaseTotal > 0 && phaseIndex !== null && phaseIndex > 0) {
    const head = `フェーズ ${phaseIndex}/${phaseTotal}`;
    return phase ? `${head} ${phase}` : head;
  }
  if (phase) return phase;
  const raw = fallbackRaw.trim();
  return raw.length > 0 ? raw : null;
}

function buildRunRowFields(
  localRun: RunUpdate | undefined,
  psRun: RunningProcessItem | undefined,
): Pick<
  ProjectRowViewModel,
  "isRunning" | "badgeText" | "badgeKind" | "badgeTitle" | "phaseLine" | "detailLine" | "sortPriority"
> | null {
  // Prefer shikiban-started run events so the same run is never shown twice.
  if (localRun?.running) {
    const p = localRun.progress;
    const stepLabel = formatStepLabel(p.step);
    const agent = isGateStep(p.step) ? "" : agentDisplayName(p.agent);
    const elapsed = formatElapsed(p.elapsed_ms);
    const phaseLine = buildPhaseLineFromParts(
      p.phase_total > 0 ? p.phase_index : null,
      p.phase_total > 0 ? p.phase_total : null,
      p.phase,
    );
    const detailParts = [stepLabel, agent, elapsed].filter((s): s is string => Boolean(s));
    return {
      isRunning: true,
      badgeText: "実行中",
      badgeKind: "running",
      badgeTitle: null,
      phaseLine,
      detailLine: detailParts.length > 0 ? detailParts.join(" · ") : null,
      sortPriority: 0,
    };
  }

  if (psRun) {
    const elapsed = formatElapsed(psRun.elapsed_ms);
    const agent = isGateStep(psRun.step) ? "" : agentDisplayName(psRun.agent);
    const isWaiting = psRun.step === "waiting_input";

    if (psRun.command === "feature" || psRun.command === "spec review") {
      const baseBadge = psRun.command === "feature" ? "仕様作成中" : "仕様レビュー中";
      const badgeText = isWaiting ? "回答待ち" : baseBadge;
      const detailParts = [agent, elapsed].filter((s): s is string => Boolean(s));
      const phaseLine =
        psRun.phase || psRun.step === "waiting_input"
          ? buildPhaseLineFromParts(psRun.phase_index, psRun.phase_total, psRun.phase)
          : psRun.progress.trim() || null;
      return {
        isRunning: true,
        badgeText,
        badgeKind: isWaiting ? "waiting" : "running",
        badgeTitle: null,
        phaseLine,
        detailLine: detailParts.length > 0 ? detailParts.join(" · ") : null,
        sortPriority: 0,
      };
    }

    const stepLabel = formatStepLabel(psRun.step);
    const phaseLine = buildPhaseLineFromParts(
      psRun.phase_index,
      psRun.phase_total,
      psRun.phase,
      psRun.progress,
    );
    const detailParts = [stepLabel, agent, elapsed].filter((s): s is string => Boolean(s));
    return {
      isRunning: true,
      badgeText: isWaiting ? "回答待ち" : "実行中",
      badgeKind: isWaiting ? "waiting" : "running",
      badgeTitle: null,
      phaseLine,
      detailLine: detailParts.length > 0 ? detailParts.join(" · ") : null,
      sortPriority: 0,
    };
  }

  return null;
}

function folderBasename(path: string, fallback: string): string {
  let trimmed = path;
  while (trimmed.length > 0 && (trimmed.endsWith("\\") || trimmed.endsWith("/"))) {
    trimmed = trimmed.slice(0, -1);
  }
  if (trimmed.length === 0) {
    return fallback;
  }
  const lastSep = Math.max(trimmed.lastIndexOf("\\"), trimmed.lastIndexOf("/"));
  const base = lastSep >= 0 ? trimmed.slice(lastSep + 1) : trimmed;
  return base.length > 0 ? base : fallback;
}

function buildProjectRowViewModel(
  project: ProjectListItem,
  selectedKey: string | null,
  state: ProjectListState,
  overrides: {
    name: string;
    includePreset: boolean;
    canRemove: boolean;
    isBase: boolean;
  },
): ProjectRowViewModel {
  const key = normalizePathKey(project.path);
  const isSelected = selectedKey !== null && key === selectedKey;
  const base = {
    path: project.path,
    name: overrides.name,
    ...(overrides.includePreset && project.preset ? { preset: project.preset } : {}),
    registered: project.registered,
    missing: project.missing,
    isSelected,
    isBase: overrides.isBase,
    canRemove: overrides.canRemove,
  };

  const runFields = buildRunRowFields(state.localRuns?.get(key), state.psRuns?.get(key));
  if (runFields !== null) {
    return { ...base, ...runFields };
  }

  if (project.missing) {
    return {
      ...base,
      isRunning: false,
      badgeText: "見つからない",
      badgeKind: "missing",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
    };
  }

  const overviewState = state.overviews?.get(key);
  if (overviewState?.status === "error") {
    return {
      ...base,
      isRunning: false,
      badgeText: "状態を取得できません",
      badgeKind: "error",
      badgeTitle: overviewState.error,
      phaseLine:
        overviewState.overview && overviewState.overview.total > 0
          ? `${overviewState.overview.completed}/${overviewState.overview.total}`
          : null,
      detailLine: null,
      sortPriority: 2,
    };
  }

  if (overviewState?.status === "loading" && overviewState.overview === null) {
    return {
      ...base,
      isRunning: false,
      badgeText: "確認中",
      badgeKind: "loading",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
    };
  }

  const overview = overviewState?.overview;
  if (overview) {
    const wt = overview.worktree ?? null;
    let badgeText = overview.stage_label;
    let badgeKind: ProjectBadgeKind;

    if (overview.stage === "done" && wt !== null) {
      if (!wt.dirty && wt.ahead > 0) {
        badgeText = "マージ待ち";
        badgeKind = "merge-ready";
      } else if (wt.ahead === 0) {
        badgeText = "基準と差なし";
        badgeKind = "done";
      } else {
        badgeKind = "done";
      }
    } else if (overview.stage === "blocked") {
      badgeKind = "blocked";
    } else if (overview.stage === "done") {
      badgeKind = "done";
    } else {
      badgeKind = "stage";
    }

    const phaseParts: string[] = [];
    if (overview.total > 0) {
      phaseParts.push(`${overview.completed}/${overview.total}`);
    }
    if (wt !== null && wt.behind > 0) {
      phaseParts.push(`基準より ${wt.behind} 件遅れ`);
    }

    return {
      ...base,
      isRunning: false,
      badgeText,
      badgeKind,
      badgeTitle: null,
      phaseLine: phaseParts.length > 0 ? phaseParts.join(" · ") : null,
      detailLine: null,
      sortPriority: overview.stage === "blocked" ? 1 : 2,
    };
  }

  if (!project.registered) {
    return {
      ...base,
      isRunning: false,
      badgeText: "ワークスペース",
      badgeKind: "workspace",
      badgeTitle: null,
      phaseLine: null,
      detailLine: null,
      sortPriority: 2,
    };
  }

  return {
    ...base,
    isRunning: false,
    badgeText: null,
    badgeKind: null,
    badgeTitle: null,
    phaseLine: null,
    detailLine: null,
    sortPriority: 2,
  };
}

/** `12/29 23:41` の形（この PC の時刻）。読めない日時は空文字。 */
export function formatShortDateTime(date: Date): string {
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** 最後のコミットの日時を各行に付け、最も新しい行に印を付ける。基準が同じ日時で並ぶときは基準だけに付ける。 */
function markLatestCommit(
  children: readonly ProjectRowViewModel[],
  state: ProjectListState,
): void {
  const overviewOf = (row: ProjectRowViewModel) =>
    state.overviews?.get(normalizePathKey(row.path));
  const timeOf = (row: ProjectRowViewModel) => overviewOf(row)?.overview?.last_commit_at ?? null;
  // 調べ終わる前に印を付けると、あとから別の行へ動いてしまう。
  const allChecked = children.every((row) => {
    const entry = overviewOf(row);
    return row.missing || (entry !== undefined && (entry.status === "error" || entry.overview !== null));
  });
  const times = children.map(timeOf).filter((time): time is number => time !== null);
  const newest = Math.max(...times);
  const baseIsNewest = children.some((row) => row.isBase && timeOf(row) === newest);
  for (const row of children) {
    const time = timeOf(row);
    if (time === null) continue;
    row.lastCommitLine = `最終コミット ${formatShortDateTime(new Date(time * 1000))}`;
    if (allChecked && time === newest && (row.isBase || !baseIsNewest)) row.isLatest = true;
  }
}

function buildGroupSummaryLine(children: readonly ProjectRowViewModel[]): string | null {
  const parts: string[] = [];
  const runningCount = children.filter((child) => child.isRunning).length;
  const blockedCount = children.filter(
    (child) => !child.isRunning && child.badgeKind === "blocked",
  ).length;
  const branchCount = children.filter((child) => !child.isBase).length;

  if (runningCount > 0) {
    parts.push(`実行中 ${runningCount}`);
  }
  if (blockedCount > 0) {
    parts.push(`停止 ${blockedCount}`);
  }
  if (branchCount > 0) {
    parts.push(`作業中のブランチ ${branchCount}`);
  }
  return parts.length > 0 ? parts.join(" · ") : null;
}

export function buildProjectRows(
  projects: readonly ProjectListItem[],
  selectedPath: string | null,
  state: ProjectListState = {},
): ProjectListEntry[] {
  const selectedKey = selectedPath !== null ? normalizePathKey(selectedPath) : null;
  const collapsedGroups = state.collapsedGroups;

  const groupedMembers = new Map<string, Array<{ index: number; project: ProjectListItem }>>();
  for (let index = 0; index < projects.length; index++) {
    const project = projects[index]!;
    const rawGroupKey = project.group_key;
    if (typeof rawGroupKey === "string" && rawGroupKey.length > 0) {
      const normalizedGroupKey = normalizePathKey(rawGroupKey);
      const list = groupedMembers.get(normalizedGroupKey);
      if (list !== undefined) {
        list.push({ index, project });
      } else {
        groupedMembers.set(normalizedGroupKey, [{ index, project }]);
      }
    }
  }

  const entries: Array<{ orderIndex: number; entry: ProjectListEntry }> = [];
  const emittedGroups = new Set<string>();

  for (let index = 0; index < projects.length; index++) {
    const project = projects[index]!;
    const rawGroupKey = project.group_key;
    const normalizedGroupKey =
      typeof rawGroupKey === "string" && rawGroupKey.length > 0
        ? normalizePathKey(rawGroupKey)
        : null;
    const members =
      normalizedGroupKey !== null ? groupedMembers.get(normalizedGroupKey) : undefined;

    if (normalizedGroupKey === null || members === undefined || members.length < 2) {
      const row = buildProjectRowViewModel(project, selectedKey, state, {
        name: project.name,
        includePreset: true,
        canRemove: project.registered,
        isBase: Boolean(project.is_base),
      });
      entries.push({
        orderIndex: index,
        entry: { kind: "single", ...row },
      });
      continue;
    }

    if (emittedGroups.has(normalizedGroupKey)) {
      continue;
    }
    emittedGroups.add(normalizedGroupKey);

    const children = members.map(({ project: member }) => {
      const branchName =
        typeof member.branch === "string" && member.branch.length > 0
          ? member.branch
          : folderBasename(member.path, member.name);
      return buildProjectRowViewModel(member, selectedKey, state, {
        name: branchName,
        includePreset: false,
        canRemove: false,
        isBase: Boolean(member.is_base),
      });
    });

    markLatestCommit(children, state);

    children.sort((a, b) => {
      const baseDiff = (a.isBase ? 0 : 1) - (b.isBase ? 0 : 1);
      if (baseDiff !== 0) return baseDiff;
      const prioDiff = a.sortPriority - b.sortPriority;
      if (prioDiff !== 0) return prioDiff;
      return (
        a.name.toLowerCase().localeCompare(b.name.toLowerCase()) ||
        a.name.localeCompare(b.name)
      );
    });

    const baseMember = members.find(({ project: m }) => Boolean(m.is_base))?.project;
    const groupName =
      (baseMember?.group_name && baseMember.group_name.length > 0
        ? baseMember.group_name
        : undefined) ??
      members.find(({ project: m }) => Boolean(m.group_name && m.group_name.length > 0))
        ?.project.group_name ??
      baseMember?.name ??
      members[0]!.project.name;
    const preset =
      (baseMember?.preset && baseMember.preset.length > 0 ? baseMember.preset : undefined) ??
      members.find(({ project: m }) => Boolean(m.preset && m.preset.length > 0))?.project
        .preset;

    const isExpanded = !(collapsedGroups?.has(normalizedGroupKey) ?? false);
    const hasSelectedChild = children.some((child) => child.isSelected);
    const isSelected = !isExpanded && hasSelectedChild;
    const registeredMember = members.find(({ project: m }) => m.registered)?.project;
    const canRemove = registeredMember !== undefined;
    const removePath = registeredMember?.path ?? members[0]!.project.path;
    const memberPaths = members.map(({ project: m }) => m.path);
    const sortPriority = Math.min(...children.map((child) => child.sortPriority));
    const orderIndex = Math.min(...members.map((m) => m.index));

    entries.push({
      orderIndex,
      entry: {
        kind: "group",
        groupKey: normalizedGroupKey,
        groupName,
        ...(preset ? { preset } : {}),
        summaryLine: buildGroupSummaryLine(children),
        isExpanded,
        isSelected,
        hasSelectedChild,
        sortPriority,
        canRemove,
        removePath,
        memberPaths,
        children,
      },
    });
  }

  entries.sort(
    (a, b) => a.entry.sortPriority - b.entry.sortPriority || a.orderIndex - b.orderIndex,
  );
  return entries.map((item) => item.entry);
}

export function formatProjectCounts(entries: readonly ProjectListEntry[]): string {
  let runningCount = 0;
  for (const entry of entries) {
    if (entry.kind === "single") {
      if (entry.isRunning) runningCount++;
    } else {
      for (const child of entry.children) {
        if (child.isRunning) runningCount++;
      }
    }
  }
  return `実行中 ${runningCount} / プロジェクト ${entries.length}`;
}

export function isSameProjectListResponse(
  prevProjects: readonly ProjectListItem[],
  prevSelected: string | null,
  next: ProjectListResponse,
): boolean {
  if (prevSelected !== next.selected) {
    return false;
  }
  if (prevProjects.length !== next.projects.length) {
    return false;
  }
  for (let i = 0; i < prevProjects.length; i++) {
    const a = prevProjects[i]!;
    const b = next.projects[i]!;
    if (
      a.path !== b.path ||
      a.name !== b.name ||
      (a.preset ?? null) !== (b.preset ?? null) ||
      a.registered !== b.registered ||
      a.missing !== b.missing ||
      (a.last_opened_at ?? null) !== (b.last_opened_at ?? null) ||
      (a.group_key ?? null) !== (b.group_key ?? null) ||
      (a.group_name ?? null) !== (b.group_name ?? null) ||
      (a.branch ?? null) !== (b.branch ?? null) ||
      Boolean(a.is_base) !== Boolean(b.is_base)
    ) {
      return false;
    }
  }
  return true;
}

export function findSelectedProject(
  projects: readonly ProjectListItem[],
  selectedPath: string | null,
): ProjectListItem | null {
  if (selectedPath === null) {
    return null;
  }
  const selectedKey = normalizePathKey(selectedPath);
  return projects.find((p) => normalizePathKey(p.path) === selectedKey) ?? null;
}

export interface ProjectListCallbacks {
  onSelect: (path: string) => void;
  onRemove: (path: string, memberPaths?: readonly string[]) => void;
  onToggleGroup?: (groupKey: string) => void;
}

function focusButton(el: HTMLButtonElement | undefined | null): void {
  if (el !== null && el !== undefined && typeof el.focus === "function") {
    el.focus({ preventScroll: true });
  }
}

function appendRowContent(
  container: HTMLButtonElement,
  row: ProjectRowViewModel,
  options: { showPreset: boolean; showBaseBadge: boolean },
): void {
  const titleRow = document.createElement("div");
  titleRow.className = "project-item-title-row";

  const nameEl = document.createElement("span");
  nameEl.className = "project-name";
  nameEl.textContent = row.name;
  titleRow.appendChild(nameEl);

  if (options.showBaseBadge && row.isBase) {
    const baseBadge = document.createElement("span");
    baseBadge.className = "badge badge-base";
    baseBadge.textContent = "基準";
    titleRow.appendChild(baseBadge);
  }

  if (row.isLatest) {
    const latestBadge = document.createElement("span");
    latestBadge.className = "badge badge-latest";
    latestBadge.textContent = "最新";
    latestBadge.title = "このプロジェクトの中で、最後のコミットが一番新しい";
    titleRow.appendChild(latestBadge);
  }

  if (options.showPreset) {
    const preset = presetLabel(row.preset);
    if (preset) {
      const kind = document.createElement("span");
      kind.className = "badge";
      kind.textContent = preset;
      titleRow.appendChild(kind);
    }
  }

  if (row.badgeText !== null && row.badgeKind !== null) {
    const badge = document.createElement("span");
    badge.className = `badge badge-${row.badgeKind}`;
    badge.textContent = row.badgeText;
    if (row.badgeTitle !== null) {
      badge.title = row.badgeTitle;
    }
    titleRow.appendChild(badge);
  }

  container.appendChild(titleRow);

  if (row.phaseLine !== null) {
    const phaseEl = document.createElement("div");
    phaseEl.className = "project-progress-line";
    phaseEl.textContent = row.phaseLine;
    container.appendChild(phaseEl);
  }

  if (row.detailLine !== null) {
    const detailEl = document.createElement("div");
    detailEl.className = "project-detail-line";
    detailEl.textContent = row.detailLine;
    container.appendChild(detailEl);
  }

  if (row.lastCommitLine) {
    const commitEl = document.createElement("div");
    commitEl.className = "project-detail-line";
    commitEl.textContent = row.lastCommitLine;
    container.appendChild(commitEl);
  }

  const pathEl = document.createElement("div");
  pathEl.className = "project-path";
  pathEl.textContent = row.path;
  pathEl.title = row.path;
  container.appendChild(pathEl);
}

export function renderProjectList(
  listEl: HTMLElement,
  entries: readonly ProjectListEntry[],
  callbacks: ProjectListCallbacks,
): void {
  const hasScroll = typeof listEl.scrollTop === "number";
  const prevScrollTop = hasScroll ? listEl.scrollTop : 0;

  let focusKey: string | null = null;
  let focusRole: string | null = null;
  let focusParentGroup: string | null = null;
  const active = typeof document !== "undefined" ? document.activeElement : null;
  if (
    active !== null &&
    active !== undefined &&
    typeof listEl.contains === "function" &&
    listEl.contains(active) &&
    typeof active.getAttribute === "function"
  ) {
    focusKey = active.getAttribute("data-focus-key");
    focusRole = active.getAttribute("data-role");
    focusParentGroup = active.getAttribute("data-parent-group");
  }

  let focusTarget: HTMLButtonElement | null = null;
  const navButtons: HTMLButtonElement[] = [];
  const groupButtons = new Map<string, HTMLButtonElement>();
  const firstChildButtons = new Map<string, HTMLButtonElement>();

  const bindNavKeydown = (
    btn: HTMLButtonElement,
    meta:
      | { kind: "single" }
      | { kind: "group"; groupKey: string; isExpanded: boolean }
      | { kind: "child"; parentGroupKey: string },
  ) => {
    btn.addEventListener("keydown", (ev: Event) => {
      const key = (ev as KeyboardEvent).key;
      const idx = navButtons.indexOf(btn);
      if (key === "ArrowDown") {
        if (idx >= 0 && idx + 1 < navButtons.length) {
          ev.preventDefault();
          focusButton(navButtons[idx + 1]);
        }
        return;
      }
      if (key === "ArrowUp") {
        if (idx > 0) {
          ev.preventDefault();
          focusButton(navButtons[idx - 1]);
        }
        return;
      }
      if (key === "Home") {
        if (navButtons.length > 0) {
          ev.preventDefault();
          focusButton(navButtons[0]);
        }
        return;
      }
      if (key === "End") {
        if (navButtons.length > 0) {
          ev.preventDefault();
          focusButton(navButtons[navButtons.length - 1]);
        }
        return;
      }
      if (meta.kind === "group") {
        if (key === "ArrowRight") {
          ev.preventDefault();
          if (!meta.isExpanded) {
            callbacks.onToggleGroup?.(meta.groupKey);
          } else {
            focusButton(firstChildButtons.get(meta.groupKey));
          }
          return;
        }
        if (key === "ArrowLeft" && meta.isExpanded) {
          ev.preventDefault();
          callbacks.onToggleGroup?.(meta.groupKey);
        }
        return;
      }
      if (meta.kind === "child" && key === "ArrowLeft") {
        ev.preventDefault();
        focusButton(groupButtons.get(meta.parentGroupKey));
      }
    });
  };

  listEl.replaceChildren();

  if (entries.length === 0) {
    const empty = document.createElement("li");
    empty.className = "project-empty";
    empty.textContent = "プロジェクトがありません。「フォルダーを追加」から追加してください。";
    listEl.appendChild(empty);
    return;
  }

  for (const entry of entries) {
    if (entry.kind === "single") {
      const rowKey = normalizePathKey(entry.path);
      const itemFocusKey = `item:${rowKey}`;
      const li = document.createElement("li");
      li.className = entry.isSelected ? "project-item selected" : "project-item";
      li.setAttribute("role", "treeitem");
      li.setAttribute("aria-selected", entry.isSelected ? "true" : "false");

      const selectBtn = document.createElement("button");
      selectBtn.type = "button";
      selectBtn.className = "project-item-main";
      selectBtn.setAttribute("data-focus-key", itemFocusKey);
      selectBtn.setAttribute("data-project-key", rowKey);
      selectBtn.setAttribute("data-role", "main");
      selectBtn.addEventListener("click", () => callbacks.onSelect(entry.path));
      bindNavKeydown(selectBtn, { kind: "single" });
      navButtons.push(selectBtn);
      if (focusKey === itemFocusKey && focusRole === "main") {
        focusTarget = selectBtn;
      }

      appendRowContent(selectBtn, entry, { showPreset: true, showBaseBadge: false });
      li.appendChild(selectBtn);

      if (entry.canRemove) {
        const removeBtn = document.createElement("button");
        removeBtn.type = "button";
        removeBtn.className = "btn btn-remove";
        removeBtn.textContent = "一覧から外す";
        removeBtn.setAttribute("data-focus-key", itemFocusKey);
        removeBtn.setAttribute("data-project-key", rowKey);
        removeBtn.setAttribute("data-role", "remove");
        removeBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          callbacks.onRemove(entry.path);
        });
        if (focusKey === itemFocusKey && focusRole === "remove") {
          focusTarget = removeBtn;
        }
        li.appendChild(removeBtn);
      }

      listEl.appendChild(li);
      continue;
    }

    const groupFocusKey = `group:${entry.groupKey}`;
    const groupLi = document.createElement("li");
    groupLi.className = "project-group";
    groupLi.setAttribute("role", "treeitem");
    groupLi.setAttribute("aria-expanded", entry.isExpanded ? "true" : "false");
    groupLi.setAttribute("aria-selected", entry.isSelected ? "true" : "false");

    const header = document.createElement("div");
    header.className = entry.isSelected
      ? "project-group-header selected"
      : "project-group-header";

    const toggleBtn = document.createElement("button");
    toggleBtn.type = "button";
    toggleBtn.className = "project-group-toggle";
    toggleBtn.setAttribute("aria-expanded", entry.isExpanded ? "true" : "false");
    toggleBtn.setAttribute("data-focus-key", groupFocusKey);
    toggleBtn.setAttribute("data-group-key", entry.groupKey);
    toggleBtn.setAttribute("data-role", "group");
    toggleBtn.addEventListener("click", () => callbacks.onToggleGroup?.(entry.groupKey));
    bindNavKeydown(toggleBtn, {
      kind: "group",
      groupKey: entry.groupKey,
      isExpanded: entry.isExpanded,
    });
    navButtons.push(toggleBtn);
    groupButtons.set(entry.groupKey, toggleBtn);
    if (focusKey === groupFocusKey && focusRole === "group") {
      focusTarget = toggleBtn;
    }

    const titleRow = document.createElement("div");
    titleRow.className = "project-item-title-row";

    const chevron = document.createElement("span");
    chevron.className = "project-group-chevron";
    chevron.textContent = entry.isExpanded ? "▾" : "▸";
    chevron.setAttribute("aria-hidden", "true");
    titleRow.appendChild(chevron);

    const nameEl = document.createElement("span");
    nameEl.className = "project-name";
    nameEl.textContent = entry.groupName;
    titleRow.appendChild(nameEl);

    const preset = presetLabel(entry.preset);
    if (preset) {
      const kind = document.createElement("span");
      kind.className = "badge";
      kind.textContent = preset;
      titleRow.appendChild(kind);
    }

    toggleBtn.appendChild(titleRow);

    if (entry.summaryLine !== null) {
      const summaryEl = document.createElement("div");
      summaryEl.className = "project-group-summary";
      summaryEl.textContent = entry.summaryLine;
      toggleBtn.appendChild(summaryEl);
    }

    header.appendChild(toggleBtn);

    if (entry.canRemove) {
      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "btn btn-remove";
      removeBtn.textContent = "一覧から外す";
      removeBtn.setAttribute("data-focus-key", groupFocusKey);
      removeBtn.setAttribute("data-group-key", entry.groupKey);
      removeBtn.setAttribute("data-role", "group-remove");
      removeBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        callbacks.onRemove(entry.removePath, entry.memberPaths);
      });
      if (focusKey === groupFocusKey && focusRole === "group-remove") {
        focusTarget = removeBtn;
      }
      header.appendChild(removeBtn);
    }

    groupLi.appendChild(header);

    if (entry.isExpanded) {
      const childrenUl = document.createElement("ul");
      childrenUl.className = "project-group-children";
      childrenUl.setAttribute("role", "group");

      for (let i = 0; i < entry.children.length; i++) {
        const child = entry.children[i]!;
        const childKey = normalizePathKey(child.path);
        const childFocusKey = `item:${childKey}`;
        const childLi = document.createElement("li");
        childLi.className = child.isSelected
          ? "project-item project-child-item selected"
          : "project-item project-child-item";
        childLi.setAttribute("role", "treeitem");
        childLi.setAttribute("aria-selected", child.isSelected ? "true" : "false");

        const childBtn = document.createElement("button");
        childBtn.type = "button";
        childBtn.className = "project-item-main";
        childBtn.setAttribute("data-focus-key", childFocusKey);
        childBtn.setAttribute("data-project-key", childKey);
        childBtn.setAttribute("data-parent-group", entry.groupKey);
        childBtn.setAttribute("data-role", "main");
        childBtn.addEventListener("click", () => callbacks.onSelect(child.path));
        bindNavKeydown(childBtn, { kind: "child", parentGroupKey: entry.groupKey });
        navButtons.push(childBtn);
        if (i === 0) {
          firstChildButtons.set(entry.groupKey, childBtn);
        }
        if (focusKey === childFocusKey && focusRole === "main") {
          focusTarget = childBtn;
        }

        appendRowContent(childBtn, child, { showPreset: false, showBaseBadge: true });
        childLi.appendChild(childBtn);
        childrenUl.appendChild(childLi);
      }

      groupLi.appendChild(childrenUl);
    }

    listEl.appendChild(groupLi);
  }

  if (hasScroll) {
    listEl.scrollTop = prevScrollTop;
  }
  if (focusTarget !== null) {
    focusButton(focusTarget);
  } else if (focusParentGroup !== null) {
    focusButton(groupButtons.get(focusParentGroup));
  }
}

export function presetLabel(preset: string | undefined): string {
  switch (preset) {
    case "minimal": return "Minimal";
    case "go-cli": return "Go CLI";
    case "go-library": return "Go Library";
    case "go-wails": return "Go Wails";
    case "kotlin-android": return "Kotlin Android";
    case "python-uv": return "Python uv";
    case "rust-cli": return "Rust CLI";
    case "rust-rune": return "Rust Rune";
    case "rust-tauri": return "Rust Tauri";
    case "ts-web": return "TypeScript Web";
    case "ts-electron": return "TypeScript Electron";
    default: return preset ? Array.from(preset).slice(0, 64).join("") : "";
  }
}
