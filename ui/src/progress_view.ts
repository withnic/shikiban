import type { ProjectOverview, ProjectStatusResponse, RunUpdate, RunningProcessItem } from "./api";
import { agentDisplayName, formatShortDateTime, formatStepLabel } from "./projects";

export type PhaseProgressStatus = "completed" | "running" | "pending" | "failed";

export interface PhaseProgressItem {
  name: string;
  status: PhaseProgressStatus;
  statusLabel: string;
  stepLabel: string | null;
  agentLabel: string | null;
}

export interface PhaseProgressModel {
  completed: number;
  total: number;
  percent: number;
  phases: PhaseProgressItem[];
  /** 最後に完了したフェーズ。`at` は記録がないとき・ランの途中では null。 */
  latest: { name: string; at: string | null } | null;
}

export interface ProgressFoldOptions {
  expanded: boolean;
  onToggle: () => void;
}

function isGateStep(step: string | null | undefined): boolean {
  return typeof step === "string" && step.endsWith("_gate");
}

function statusLabelFor(status: PhaseProgressStatus): string {
  switch (status) {
    case "completed":
      return "完了";
    case "running":
      return "実行中";
    case "failed":
      return "失敗";
    case "pending":
      return "未着手";
  }
}

function mapRawStatus(raw: string): PhaseProgressStatus {
  switch (raw) {
    case "completed":
      return "completed";
    case "implementing":
    case "implemented":
    case "reviewing":
      return "running";
    case "failed":
    case "blocked":
      return "failed";
    default:
      return "pending";
  }
}

/**
 * 実行中または直近のランから、現在のフェーズ名（仕様書の既定選択に使う）を取り出す。
 */
export function getActivePhaseName(
  localRun: RunUpdate | undefined,
  psRun: RunningProcessItem | undefined,
): string | null {
  if (localRun?.running && localRun.progress.phase) {
    return localRun.progress.phase;
  }
  if (psRun?.command === "run" && psRun.phase) {
    return psRun.phase;
  }
  return null;
}

/**
 * 最後に完了したフェーズを選ぶ。今のランで終わったばかりのもの → 完了日時が最も新しいもの →
 * 日時の記録がなければ並び順で最後の完了、の順に決める。
 */
function findLatestCompleted(
  completedNames: readonly string[],
  overview: ProjectOverview | null,
  localRun: RunUpdate | undefined,
): PhaseProgressModel["latest"] {
  const ledger = new Map(
    (overview?.phases ?? [])
      .filter((entry) => entry.status === "completed")
      .map((entry) => [entry.name, entry.at ?? null] as const),
  );
  if (localRun !== undefined) {
    const justDone = localRun.progress.phases
      .filter(([name, state]) => state === "completed" && !ledger.has(name))
      .map(([name]) => name)
      .filter((name) => completedNames.includes(name));
    const name = justDone[justDone.length - 1];
    if (name !== undefined) return { name, at: null };
  }
  let latest: PhaseProgressModel["latest"] = null;
  let latestTime = Number.NEGATIVE_INFINITY;
  for (const name of completedNames) {
    const at = ledger.get(name) ?? null;
    const time = at === null ? Number.NaN : Date.parse(at);
    if (time >= latestTime) {
      latest = { name, at };
      latestTime = time;
    }
  }
  const last = completedNames[completedNames.length - 1];
  return latest ?? (last === undefined ? null : { name: last, at: null });
}

export function formatCompletedAt(at: string): string {
  const text = formatShortDateTime(new Date(at));
  return text === "" ? "" : `${text} 完了`;
}

/**
 * 中央の列「進捗」タブの完了数バーとフェーズ一覧のモデルを組み立てる。
 */
export function buildPhaseProgressModel(
  overview: ProjectOverview | null,
  localRun: RunUpdate | undefined,
  psRun: RunningProcessItem | undefined,
  statusRes: ProjectStatusResponse | null,
): PhaseProgressModel {
  const statusMap = new Map<string, PhaseProgressStatus>();
  const order: string[] = [];
  const addPhase = (name: string, status: PhaseProgressStatus) => {
    if (!statusMap.has(name)) {
      order.push(name);
    }
    statusMap.set(name, status);
  };

  if (overview && overview.phases.length > 0) {
    for (const entry of overview.phases) {
      addPhase(entry.name, entry.status === "completed" ? "completed" : "pending");
    }
  } else if (statusRes?.status && statusRes.status.runner.phases.length > 0) {
    const pendingSet =
      statusRes.status.runner.pending_phases != null
        ? new Set(statusRes.status.runner.pending_phases)
        : null;
    for (const name of statusRes.status.runner.phases) {
      const st: PhaseProgressStatus =
        pendingSet === null ? "pending" : pendingSet.has(name) ? "pending" : "completed";
      addPhase(name, st);
    }
  }

  // ローカルランの情報があれば、新しいフェーズや失敗・完了の状態を反映する。
  if (localRun && localRun.progress.phases.length > 0) {
    const overviewDone = overview?.stage === "done";
    for (const [name, rawState] of localRun.progress.phases) {
      const mapped = mapRawStatus(rawState);
      const existing = statusMap.get(name);
      if (existing === undefined) {
        addPhase(name, mapped);
      } else if (localRun.running) {
        statusMap.set(name, mapped);
      } else if (!overviewDone && mapped === "failed" && existing === "pending") {
        statusMap.set(name, "failed");
      }
    }
  }

  let activePhase: string | null = null;
  let activeStep: string | null = null;
  let activeAgent: string | null = null;

  if (localRun?.running) {
    activePhase = localRun.progress.phase;
    activeStep = localRun.progress.step;
    activeAgent = localRun.progress.agent;
  } else if (psRun && psRun.command === "run") {
    activePhase = psRun.phase;
    activeStep = psRun.step;
    activeAgent = psRun.agent;
  }

  if (activePhase) {
    if (!statusMap.has(activePhase)) {
      addPhase(activePhase, "running");
    } else {
      statusMap.set(activePhase, "running");
    }
  }

  const phases: PhaseProgressItem[] = order.map((name) => {
    const status = statusMap.get(name) ?? "pending";
    const isCurrentRunning = status === "running" && activePhase === name;
    const stepLabel = isCurrentRunning ? formatStepLabel(activeStep) : null;
    const agentLabel =
      isCurrentRunning && !isGateStep(activeStep)
        ? agentDisplayName(activeAgent) || null
        : null;
    return {
      name,
      status,
      statusLabel: statusLabelFor(status),
      stepLabel,
      agentLabel,
    };
  });

  const total = phases.length;
  const completed = phases.filter((p) => p.status === "completed").length;
  const percent = total > 0 ? Math.round((completed / total) * 100) : 0;
  const latest = findLatestCompleted(
    phases.filter((p) => p.status === "completed").map((p) => p.name),
    overview,
    localRun,
  );
  return { completed, total, percent, phases, latest };
}

export function renderProgressSection(
  container: HTMLElement,
  model: PhaseProgressModel,
  fold?: ProgressFoldOptions,
): void {
  const hadFocus =
    typeof document.getElementById === "function" &&
    document.activeElement != null &&
    document.activeElement === document.getElementById("phase-fold-btn");
  container.replaceChildren();
  if (model.total === 0) {
    return;
  }

  const card = document.createElement("section");
  card.className = "progress-card";
  card.setAttribute("aria-label", "フェーズ進捗");

  const header = document.createElement("div");
  header.className = "progress-header";

  const title = document.createElement("h3");
  title.className = "progress-title";
  title.textContent = "フェーズ進捗";

  const count = document.createElement("span");
  count.className = "progress-count";
  count.textContent = `完了 ${model.completed} / ${model.total}`;

  header.append(title, count);

  const track = document.createElement("div");
  track.className = "progress-bar-track";
  track.setAttribute("role", "progressbar");
  track.setAttribute("aria-valuemin", "0");
  track.setAttribute("aria-valuemax", String(model.total));
  track.setAttribute("aria-valuenow", String(model.completed));
  track.setAttribute("aria-label", `完了 ${model.completed} / ${model.total}`);

  const fill = document.createElement("div");
  fill.className = "progress-bar-fill";
  fill.style.width = `${model.percent}%`;
  track.appendChild(fill);

  const isOlderCompleted = (phase: PhaseProgressItem): boolean =>
    phase.status === "completed" && phase.name !== model.latest?.name;
  const olderCount = model.phases.filter(isOlderCompleted).length;
  const collapsed = fold !== undefined && !fold.expanded;
  let foldBtn: HTMLButtonElement | null = null;
  if (fold !== undefined && olderCount > 0) {
    foldBtn = document.createElement("button");
    foldBtn.id = "phase-fold-btn";
    foldBtn.type = "button";
    foldBtn.className = "phase-fold-btn";
    foldBtn.setAttribute("aria-expanded", fold.expanded ? "true" : "false");
    foldBtn.textContent = fold.expanded
      ? `▾ 前に完了した ${olderCount} 件を隠す`
      : `▸ 前に完了した ${olderCount} 件を表示`;
    foldBtn.addEventListener("click", fold.onToggle);
  }

  const list = document.createElement("ol");
  list.className = "phase-list";
  for (const phase of model.phases) {
    if (collapsed && isOlderCompleted(phase)) continue;
    const li = document.createElement("li");
    li.className = `phase-row phase-${phase.status}`;
    if (phase.status === "running") {
      li.setAttribute("aria-current", "step");
    }

    const badge = document.createElement("span");
    badge.className = `badge phase-badge phase-badge-${phase.status}`;
    badge.textContent = phase.statusLabel;

    const name = document.createElement("span");
    name.className = "phase-name";
    name.textContent = phase.name;

    li.append(badge, name);

    const isLatest = phase.status === "completed" && phase.name === model.latest?.name;
    if (isLatest) {
      li.className += " phase-latest";
      const mark = document.createElement("span");
      mark.className = "badge phase-badge-latest";
      mark.textContent = "最新";
      li.appendChild(mark);
    }
    const completedAt =
      isLatest && model.latest?.at != null ? formatCompletedAt(model.latest.at) : null;

    const detail = [phase.stepLabel, phase.agentLabel, completedAt]
      .filter((s): s is string => Boolean(s))
      .join(" · ");
    if (detail) {
      const meta = document.createElement("span");
      meta.className = "phase-meta";
      meta.textContent = detail;
      li.appendChild(meta);
    }

    list.appendChild(li);
  }

  card.append(header, track);
  if (foldBtn !== null) card.appendChild(foldBtn);
  card.appendChild(list);
  container.appendChild(card);
  if (hadFocus) foldBtn?.focus();
}
