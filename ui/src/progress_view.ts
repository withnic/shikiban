import type { ProjectOverview, ProjectStatusResponse, RunUpdate, RunningProcessItem } from "./api";
import { agentDisplayName, formatStepLabel } from "./projects";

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
  return { completed, total, percent, phases };
}

export function renderProgressSection(
  container: HTMLElement,
  model: PhaseProgressModel,
): void {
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

  const list = document.createElement("ol");
  list.className = "phase-list";
  for (const phase of model.phases) {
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

    const detail = [phase.stepLabel, phase.agentLabel]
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

  card.append(header, track, list);
  container.appendChild(card);
}
