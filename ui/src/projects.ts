import type { ProjectListItem, RunUpdate, RunningProcessItem } from "./api";
import type { ProjectOverviewState } from "./dashboard_poller";

export type ProjectBadgeKind =
  | "running"
  | "waiting"
  | "blocked"
  | "done"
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
  badgeText: string | null;
  badgeKind: ProjectBadgeKind | null;
  badgeTitle: string | null;
  phaseLine: string | null;
  detailLine: string | null;
  sortPriority: number;
  canRemove: boolean;
}

export interface ProjectListState {
  localRuns?: ReadonlyMap<string, RunUpdate>;
  psRuns?: ReadonlyMap<string, RunningProcessItem>;
  overviews?: ReadonlyMap<string, ProjectOverviewState>;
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

export function buildProjectRows(
  projects: readonly ProjectListItem[],
  selectedPath: string | null,
  state: ProjectListState = {},
): ProjectRowViewModel[] {
  const selectedKey = selectedPath !== null ? normalizePathKey(selectedPath) : null;
  const localRuns = state.localRuns;
  const psRuns = state.psRuns;
  const overviews = state.overviews;

  const indexed = projects.map((project, index) => {
    const key = normalizePathKey(project.path);
    const isSelected = selectedKey !== null && key === selectedKey;
    const base = {
      path: project.path,
      name: project.name,
      ...(project.preset ? { preset: project.preset } : {}),
      registered: project.registered,
      missing: project.missing,
      isSelected,
      canRemove: project.registered,
    };

    const runFields = buildRunRowFields(localRuns?.get(key), psRuns?.get(key));
    if (runFields !== null) {
      return { index, row: { ...base, ...runFields } };
    }

    if (project.missing) {
      return {
        index,
        row: {
          ...base,
          isRunning: false,
          badgeText: "見つからない",
          badgeKind: "missing" as const,
          badgeTitle: null,
          phaseLine: null,
          detailLine: null,
          sortPriority: 2,
        },
      };
    }

    const overviewState = overviews?.get(key);
    if (overviewState?.status === "error") {
      return {
        index,
        row: {
          ...base,
          isRunning: false,
          badgeText: "状態を取得できません",
          badgeKind: "error" as const,
          badgeTitle: overviewState.error,
          phaseLine:
            overviewState.overview && overviewState.overview.total > 0
              ? `${overviewState.overview.completed}/${overviewState.overview.total}`
              : null,
          detailLine: null,
          sortPriority: 2,
        },
      };
    }

    if (overviewState?.status === "loading" && overviewState.overview === null) {
      return {
        index,
        row: {
          ...base,
          isRunning: false,
          badgeText: "確認中",
          badgeKind: "loading" as const,
          badgeTitle: null,
          phaseLine: null,
          detailLine: null,
          sortPriority: 2,
        },
      };
    }

    const overview = overviewState?.overview;
    if (overview) {
      const badgeKind: ProjectBadgeKind =
        overview.stage === "blocked"
          ? "blocked"
          : overview.stage === "done"
            ? "done"
            : "stage";
      const phaseLine =
        overview.total > 0 ? `${overview.completed}/${overview.total}` : null;
      return {
        index,
        row: {
          ...base,
          isRunning: false,
          badgeText: overview.stage_label,
          badgeKind,
          badgeTitle: null,
          phaseLine,
          detailLine: null,
          sortPriority: overview.stage === "blocked" ? 1 : 2,
        },
      };
    }

    if (!project.registered) {
      return {
        index,
        row: {
          ...base,
          isRunning: false,
          badgeText: "ワークスペース",
          badgeKind: "workspace" as const,
          badgeTitle: null,
          phaseLine: null,
          detailLine: null,
          sortPriority: 2,
        },
      };
    }

    return {
      index,
      row: {
        ...base,
        isRunning: false,
        badgeText: null,
        badgeKind: null,
        badgeTitle: null,
        phaseLine: null,
        detailLine: null,
        sortPriority: 2,
      },
    };
  });

  indexed.sort((a, b) => a.row.sortPriority - b.row.sortPriority || a.index - b.index);
  return indexed.map((entry) => entry.row);
}

export function formatProjectCounts(rows: readonly ProjectRowViewModel[]): string {
  const runningCount = rows.filter((row) => row.isRunning).length;
  return `実行中 ${runningCount} / 全 ${rows.length}`;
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
  onRemove: (path: string) => void;
}

export function renderProjectList(
  listEl: HTMLElement,
  rows: readonly ProjectRowViewModel[],
  callbacks: ProjectListCallbacks,
): void {
  const hasScroll = typeof listEl.scrollTop === "number";
  const prevScrollTop = hasScroll ? listEl.scrollTop : 0;

  let focusKey: string | null = null;
  let focusRole: string | null = null;
  const active = typeof document !== "undefined" ? document.activeElement : null;
  if (
    active !== null &&
    typeof listEl.contains === "function" &&
    listEl.contains(active) &&
    typeof active.getAttribute === "function"
  ) {
    focusKey = active.getAttribute("data-project-key");
    focusRole = active.getAttribute("data-role");
  }

  let focusTarget: HTMLButtonElement | null = null;
  listEl.replaceChildren();

  if (rows.length === 0) {
    const empty = document.createElement("li");
    empty.className = "project-empty";
    empty.textContent = "プロジェクトがありません。「フォルダーを追加」から追加してください。";
    listEl.appendChild(empty);
    return;
  }

  for (const row of rows) {
    const rowKey = normalizePathKey(row.path);
    const li = document.createElement("li");
    li.className = row.isSelected ? "project-item selected" : "project-item";

    const selectBtn = document.createElement("button");
    selectBtn.type = "button";
    selectBtn.className = "project-item-main";
    selectBtn.setAttribute("data-project-key", rowKey);
    selectBtn.setAttribute("data-role", "main");
    selectBtn.addEventListener("click", () => callbacks.onSelect(row.path));
    if (focusKey === rowKey && focusRole === "main") {
      focusTarget = selectBtn;
    }

    const titleRow = document.createElement("div");
    titleRow.className = "project-item-title-row";

    const nameEl = document.createElement("span");
    nameEl.className = "project-name";
    nameEl.textContent = row.name;
    titleRow.appendChild(nameEl);
    const preset = presetLabel(row.preset);
    if (preset) {
      const kind = document.createElement("span");
      kind.className = "badge";
      kind.textContent = preset;
      titleRow.appendChild(kind);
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

    selectBtn.appendChild(titleRow);

    if (row.phaseLine !== null) {
      const phaseEl = document.createElement("div");
      phaseEl.className = "project-progress-line";
      phaseEl.textContent = row.phaseLine;
      selectBtn.appendChild(phaseEl);
    }

    if (row.detailLine !== null) {
      const detailEl = document.createElement("div");
      detailEl.className = "project-detail-line";
      detailEl.textContent = row.detailLine;
      selectBtn.appendChild(detailEl);
    }

    const pathEl = document.createElement("div");
    pathEl.className = "project-path";
    pathEl.textContent = row.path;
    pathEl.title = row.path;
    selectBtn.appendChild(pathEl);

    li.appendChild(selectBtn);

    if (row.canRemove) {
      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "btn btn-remove";
      removeBtn.textContent = "一覧から外す";
      removeBtn.setAttribute("data-project-key", rowKey);
      removeBtn.setAttribute("data-role", "remove");
      removeBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        callbacks.onRemove(row.path);
      });
      if (focusKey === rowKey && focusRole === "remove") {
        focusTarget = removeBtn;
      }
      li.appendChild(removeBtn);
    }

    listEl.appendChild(li);
  }

  if (hasScroll) {
    listEl.scrollTop = prevScrollTop;
  }
  if (focusTarget !== null && typeof focusTarget.focus === "function") {
    focusTarget.focus({ preventScroll: true });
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
