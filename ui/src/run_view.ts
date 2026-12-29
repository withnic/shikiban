import { startWithNetworkCheck, TIMEOUT_CHOICES, timeoutLabel } from "./run_checks";
import { type AgentLimit, type AgentStatus, type RunDefaults, type RunUpdate, type RunnerStatus, type RunningProcessItem } from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { activeLimit, agentLabel, agentLimits, limitBlocker, onAgentLimitsChanged } from "./limits";
import { clearLimitButton } from "./limit_actions";
import { agentDisplayName, formatElapsed, formatStepLabel } from "./projects";
import { formatError } from "./toast";

/**
 * 担当の選択肢。上限中のエージェントは残り時間を付けて選べなくする。
 * 選んであった担当が上限中なら、その選択は残す（理由は runStartBlocker で出し、復帰すると押せるようになる）。
 */
export function agentChoices(
  agents: readonly AgentStatus[],
  preferred: string,
  limits: Readonly<Record<string, AgentLimit>> = {},
  now: Date = new Date(),
) {
  const usable = agents.filter((agent) => agent.available && activeLimit(limits, agent.name, now) === null);
  const preferredAgent = agents.find((agent) => agent.name === preferred && agent.available);
  return {
    options: agents.map(({ name, available }) => {
      const limit = activeLimit(limits, name, now);
      return {
        value: name,
        label: !available ? `${name}（利用不可）` : agentLabel(name, limit, now),
        disabled: !available || limit !== null,
      };
    }),
    selected: preferredAgent?.name ?? usable[0]?.name ?? "",
  };
}

function fillAgentSelect(select: HTMLSelectElement, agents: readonly AgentStatus[], preferred: string): void {
  const choices = agentChoices(agents, preferred, agentLimits());
  select.replaceChildren(...choices.options.map((choice) => {
    const option = new Option(choice.label, choice.value);
    option.disabled = choice.disabled;
    return option;
  }));
  select.value = choices.selected;
}

function agentSelect(agents: readonly AgentStatus[], preferred: string): HTMLSelectElement {
  const select = document.createElement("select");
  fillAgentSelect(select, agents, preferred);
  return select;
}

type RunPhaseMode = "resume";

export function defaultRunPhaseMode(
  { latest_run: latest }: Pick<RunnerStatus, "latest_run">,
): RunPhaseMode | null {
  if (!latest) return null;
  // 段階の resume_recommended（core の is_interrupted_run）と同じく、completed でも完了数が足りなければ再開を選ぶ。
  if (latest.status !== "completed" || latest.completed < latest.total) return "resume";
  return null;
}

/** 開始ダイアログのレビュー設定は、前回の選択や保存値にかかわらず常に「なし」（仕様 022 §3.1）。 */
export function initialReviewMode(_defaults?: Partial<RunDefaults>): "none" {
  return "none";
}

type Check = Pick<HTMLInputElement, "checked" | "addEventListener">;

/** 再開・フェーズを選ぶ（仕様 020）は、どちらか 1 つだけを選べる（どちらも選ばなくてもよい）。 */
export function bindRunPhaseSelection(
  resume: Check,
  chosenPhase: Check,
  mode: RunPhaseMode | null,
): void {
  resume.checked = mode === "resume";
  chosenPhase.checked = false;
  const all = [resume, chosenPhase];
  for (const box of all) {
    box.addEventListener("change", () => {
      if (!box.checked) return;
      for (const other of all) if (other !== box) other.checked = false;
    });
  }
}

/** フェーズを選ぶときの既定。未完了の最初のフェーズ、わからなければ最初のフェーズ。 */
export function defaultChosenPhase(runner: Pick<RunnerStatus, "phases" | "pending_phases">): string {
  return runner.pending_phases?.find((name) => runner.phases.includes(name)) ?? runner.phases[0] ?? "";
}

export interface RunStartChoice {
  implementer: string;
  mode: string;
  reviewer: string;
  allowDirty: boolean;
  confirmDirty: boolean;
}

/** 選んだ担当のうち、上限中のもの（実装担当が先）。 */
export function limitedAgent(
  choice: Pick<RunStartChoice, "implementer" | "mode" | "reviewer">,
  limits: Readonly<Record<string, AgentLimit>>,
  now: Date = new Date(),
): { agent: string; limit: AgentLimit } | null {
  const used = [choice.implementer, ...(choice.mode === "other" ? [choice.reviewer] : [])];
  for (const agent of used) {
    const limit = agent ? activeLimit(limits, agent, now) : null;
    if (limit !== null) return { agent, limit };
  }
  return null;
}

/** 「run 開始」を押せない理由。押せるときは空文字。 */
export function runStartBlocker(
  choice: RunStartChoice,
  limits: Readonly<Record<string, AgentLimit>> = {},
  now: Date = new Date(),
): string {
  if (!choice.implementer) return "利用可能な実装担当がいません。";
  if (choice.mode === "other") {
    if (!choice.reviewer) return "別のレビュー担当を選んでください。";
    if (choice.reviewer === choice.implementer) {
      return "レビュー担当が実装担当と同じです。「実装担当と同じ」にするか、別の担当を選んでください。";
    }
  }
  const limited = limitedAgent(choice, limits, now);
  if (limited !== null) return limitBlocker(limited.agent, limited.limit, now);
  if (choice.allowDirty && !choice.confirmDirty) return "未コミットの変更がある状態で実行することを確認してください。";
  return "";
}

/** 実装担当を「別のレビュー担当」と同じものに替えたときは、「実装担当と同じ」に切り替える（結果は同じ担当になる）。 */
export function reviewModeAfterImplementerChange(mode: string, implementer: string, reviewer: string): string {
  return mode === "other" && implementer === reviewer ? "same" : mode;
}

export function showRunDialog(
  project: string,
  runner: RunnerStatus,
  defaults: RunDefaults,
  onStarted: () => void,
): void {
  const dialog = openDialog("run 開始");
  const implementer = agentSelect(runner.agents, defaults.implementer);
  const reviewer = agentSelect(runner.agents, defaults.reviewer);
  const mode = document.createElement("select");
  mode.add(new Option("なし", "none"));
  mode.add(new Option("実装担当と同じ", "same"));
  mode.add(new Option("別の担当", "other"));
  mode.value = initialReviewMode(defaults);

  const resume = checkbox(false);
  const choosePhase = checkbox(false);
  bindRunPhaseSelection(resume, choosePhase, defaultRunPhaseMode(runner));
  const phaseSelect = document.createElement("select");
  for (const name of runner.phases) phaseSelect.add(new Option(name, name));
  phaseSelect.value = defaultChosenPhase(runner);
  const phaseOnly = checkbox(false);
  const phaseFields = document.createElement("div");
  phaseFields.className = "run-phase-fields";
  phaseFields.append(
    dialogField("始めるフェーズ", phaseSelect),
    dialogField("このフェーズだけ動かす（--phase。外すとこのフェーズ以降を動かす --from）", phaseOnly),
  );
  const allowDirty = checkbox(false);
  const confirmDirty = checkbox(false);
  const notify = checkbox(defaults.notify);
  const timeout = document.createElement("select");
  timeout.add(new Option("プリセットの既定", ""));
  for (const minutes of TIMEOUT_CHOICES) timeout.add(new Option(timeoutLabel(minutes), String(minutes)));
  const reviewerField = dialogField("別のレビュー担当", reviewer);
  const confirmation = dialogField("未コミットの変更がある状態で実行することを確認しました", confirmDirty);
  const message = dialogText("pre", "");
  message.setAttribute("role", "alert");
  const blocker = dialogText("p", "");
  blocker.className = "run-start-blocker";
  const limitActions = document.createElement("div");
  limitActions.className = "limit-actions";

  let starting = false;
  const start = dialogButton("run 開始", () => {
    if (start.disabled) return;
    starting = true;
    update();
    message.textContent = "";
    const options = {
      implementer: implementer.value,
      reviewer: mode.value === "other" ? reviewer.value : null,
      no_review: mode.value === "none",
      resume: resume.checked,
      allow_dirty: allowDirty.checked,
      notify: notify.checked,
      timeout_minutes: timeout.value === "" ? null : Number(timeout.value),
      phase: choosePhase.checked && phaseSelect.value !== ""
        ? { name: phaseSelect.value, only: phaseOnly.checked }
        : null,
    };
    void (async () => {
      if (!await startWithNetworkCheck(project, options)) return;
      dialog.close();
      onStarted();
    })().catch((err: unknown) => {
      message.textContent = formatError(err).text;
    }).finally(() => {
      starting = false;
      update();
    });
  }, true);
  const cancel = dialogButton("キャンセル", () => dialog.close());
  function update() {
    const other = mode.value === "other";
    reviewerField.hidden = !other;
    phaseFields.hidden = !choosePhase.checked;
    confirmation.hidden = !allowDirty.checked;
    if (!allowDirty.checked) confirmDirty.checked = false;
    const choice = {
      implementer: implementer.value,
      mode: mode.value,
      reviewer: reviewer.value,
      allowDirty: allowDirty.checked,
      confirmDirty: confirmDirty.checked,
    };
    const reason = runStartBlocker(choice, agentLimits());
    blocker.textContent = reason;
    blocker.hidden = reason === "";
    const limited = limitedAgent(choice, agentLimits());
    limitActions.replaceChildren(...(limited === null ? [] : [clearLimitButton(limited.agent, limited.agent)]));
    limitActions.hidden = limited === null;
    start.disabled = starting || reason !== "";
    cancel.disabled = starting;
  }

  implementer.addEventListener("change", () => {
    mode.value = reviewModeAfterImplementerChange(mode.value, implementer.value, reviewer.value);
  });
  dialog.addEventListener("change", update);
  dialog.addEventListener("cancel", (event) => { if (starting) event.preventDefault(); });
  // 残り時間を 1 分ごとに更新し、復帰や解除で選べるようにする。
  const stopLimits = onAgentLimitsChanged(() => {
    fillAgentSelect(implementer, runner.agents, implementer.value);
    fillAgentSelect(reviewer, runner.agents, reviewer.value);
    update();
  });
  dialog.addEventListener("close", stopLimits, { once: true });
  const footer = document.createElement("footer");
  footer.append(cancel, start);
  dialog.append(
    dialogText("h2", "run 開始"),
    dialogField("実装担当", implementer),
    dialogField("レビュー担当", mode),
    reviewerField,
    dialogField("前回の続きから再開（--resume）", resume),
    ...(runner.phases.length === 0 ? [] : [
      dialogField("フェーズを選んで始める（完了済みでもやり直す）", choosePhase),
      phaseFields,
    ]),
    dialogField("未コミットの変更を許可（--allow-dirty）", allowDirty),
    confirmation,
    dialogField("通知（--notify）", notify),
    dialogField("1 回の制限時間（--timeout）", timeout),
    blocker,
    limitActions,
    message,
    footer,
  );
  update();
}

function checkbox(checked: boolean): HTMLInputElement {
  const input = document.createElement("input");
  input.type = "checkbox";
  input.checked = checked;
  return input;
}

const results = {
  planned: "実行計画", completed: "完了", blocked: "停止",
  failed: "失敗", canceled: "中止", timed_out: "タイムアウト",
};

/** 手順の表示。ゲート（reifu 017）はコマンドと何回目かを添える。 */
export function formatStep(progress: Pick<RunUpdate["progress"], "step" | "gate_command" | "gate_attempt">): string | null {
  const { step } = progress;
  if (step === "implement_gate" || step === "review_gate") {
    const detail = [progress.gate_command, progress.gate_attempt == null ? null : `${progress.gate_attempt} 回目`]
      .filter(Boolean).join("・");
    return detail ? `コミット前の検査（${detail}）` : "コミット前の検査";
  }
  if (step === "implement_gate_fix" || step === "review_gate_fix") return "検査の直し";
  return step;
}

export function formatRunProgress(progress: RunUpdate["progress"]): string {
  return [
    progress.phase_total ? `フェーズ ${progress.phase_index} / ${progress.phase_total}` : "",
    progress.phase,
    formatStep(progress),
    progress.agent,
    `${Math.floor(progress.elapsed_ms / 1000)} 秒`,
  ].filter(Boolean).join(" · ");
}

export type FlowState = "done" | "active" | "todo" | "failed" | "stopped";

export interface RunFlow {
  title: string;
  nodes: { label: string; agent: string | null; state: FlowState }[];
  /** nodes[i] から nodes[i + 1] への矢印。flowing は動いている矢印。 */
  arrows: { state: "done" | "flowing" | "todo" | "stopped"; note: string | null }[];
  /** 読み上げ用の一文。 */
  summary: string;
}

/**
 * 今のフェーズの流れ（実装 → レビュー → 次のフェーズか完了）を組み立てる（仕様 019）。
 * 実行計画（--dry-run）やフェーズがまだないときは null。
 */
export function buildRunFlow(progress: RunUpdate["progress"], running: boolean): RunFlow | null {
  if (progress.result === "planned" || progress.phase === null) return null;
  const index = progress.phases.findIndex(([name]) => name === progress.phase);
  const next = index >= 0 ? progress.phases[index + 1]?.[0] : undefined;
  const nodes: RunFlow["nodes"] = [{ label: "実装", agent: progress.implementer || null, state: "todo" }];
  if (!progress.no_review) nodes.push({ label: "レビュー", agent: progress.reviewer || null, state: "todo" });
  nodes.push({ label: next ?? "完了", agent: null, state: "todo" });
  const arrows: RunFlow["arrows"] = nodes.slice(1).map(() => ({ state: "todo", note: null }));

  const step = progress.step ?? "";
  const phaseDone = index >= 0 && progress.phases[index]![1] === "completed";
  // 今いる箱。実装は 0、レビューは 1、フェーズが終わったら最後の箱。
  let at = phaseDone || progress.result === "completed" ? nodes.length - 1
    : step.startsWith("review") && !progress.no_review ? 1
    : step.startsWith("implement") ? 0
    : -1;
  if (at === -1 && running) at = 0;
  if (at >= 0) {
    if (progress.agent && at < nodes.length - 1) nodes[at]!.agent = progress.agent;
    for (let i = 0; i < at; i++) {
      nodes[i]!.state = "done";
      arrows[i]!.state = "done";
    }
    const stopped = progress.result !== null || !running;
    if (at === nodes.length - 1) {
      nodes[at]!.state = "done";
    } else if (!stopped) {
      nodes[at]!.state = "active";
      arrows[at]!.state = "flowing";
      if (step.endsWith("_gate")) {
        arrows[at]!.note = progress.gate_attempt ? `検査中（${progress.gate_attempt} 回目）` : "検査中";
      } else if (step.endsWith("_gate_fix")) {
        arrows[at]!.note = "検査の直し";
      }
    } else {
      nodes[at]!.state = progress.result === "canceled" || progress.result === null ? "stopped" : "failed";
      arrows[at]!.state = "stopped";
    }
  }

  const position = progress.phase_total ? `フェーズ ${progress.phase_index} / ${progress.phase_total}` : "";
  const title = [position, progress.phase].filter(Boolean).join("  ");
  const current = nodes.find((node) => node.state === "active");
  const summary = current
    ? `${title}: ${current.label}中${current.agent ? `（${current.agent}）` : ""}。この後は${nodes[nodes.indexOf(current) + 1]!.label}`
    : title;
  return { title, nodes, arrows, summary };
}

function renderRunFlow(flow: RunFlow, progress: RunUpdate["progress"]): HTMLElement {
  const box = document.createElement("div");
  box.className = "run-flow";
  box.setAttribute("role", "group");
  box.setAttribute("aria-label", flow.summary);
  const title = dialogText("div", flow.title);
  title.className = "run-flow-title";
  title.append(dialogText("span", `${Math.floor(progress.elapsed_ms / 1000)} 秒`));
  const steps = document.createElement("div");
  steps.className = "run-flow-steps";
  for (const [i, node] of flow.nodes.entries()) {
    const box = document.createElement("div");
    box.className = `flow-node flow-${node.state}`;
    if (node.state === "active") box.setAttribute("aria-current", "step");
    const mark = { done: "✓", active: "●", todo: "", failed: "✕", stopped: "■" }[node.state];
    box.append(dialogText("span", `${mark ? `${mark} ` : ""}${node.label}`));
    if (node.agent) box.append(dialogText("small", node.agent));
    steps.append(box);
    const arrow = flow.arrows[i];
    if (arrow) {
      const line = document.createElement("div");
      line.className = `flow-arrow flow-arrow-${arrow.state}`;
      line.setAttribute("aria-hidden", "true");
      if (arrow.note) {
        const note = dialogText("span", arrow.note);
        note.className = "flow-note";
        if (progress.gate_command) note.title = progress.gate_command;
        line.append(note);
      }
      steps.append(line);
    }
  }
  box.append(title, steps);
  return box;
}

export function formatTerminalRunSummary(psRun: RunningProcessItem): string {
  const isGate = typeof psRun.step === "string" && psRun.step.endsWith("_gate");
  const phasePart =
    psRun.phase_total !== null && psRun.phase_total > 0 && psRun.phase_index !== null && psRun.phase_index > 0
      ? `フェーズ ${psRun.phase_index} / ${psRun.phase_total}${psRun.phase ? ` · ${psRun.phase}` : ""}`
      : psRun.phase ?? psRun.progress.trim();
  const stepPart = formatStepLabel(psRun.step);
  const agentPart = isGate ? "" : agentDisplayName(psRun.agent);
  const elapsedPart = formatElapsed(psRun.elapsed_ms);
  return [phasePart, stepPart, agentPart, elapsedPart].filter(Boolean).join(" · ");
}

export function renderTerminalRunView(
  slot: HTMLElement,
  psRun: RunningProcessItem,
): void {
  const card = document.createElement("section");
  card.className = "stage-card run-card run-card-terminal";
  const header = document.createElement("header");
  const heading = psRun.canceling ? "ターミナルで中止中…" : "ターミナルで実行中";
  header.append(dialogText("strong", heading));
  // ターミナルで始めたランには中止ボタンを出さない（仕様 022 §3.5）。
  const summary = dialogText("p", formatTerminalRunSummary(psRun));
  summary.className = "terminal-run-summary";
  card.append(header, summary);
  slot.replaceChildren(card);
}

export function renderRunView(
  slot: HTMLElement,
  update: RunUpdate | undefined,
  canceling: boolean,
  onCancel: () => void,
  psRun?: RunningProcessItem,
): void {
  if (!update?.running && psRun !== undefined) {
    renderTerminalRunView(slot, psRun);
    return;
  }
  if (update === undefined) {
    slot.replaceChildren();
    return;
  }
  const { progress, running } = update;
  const existingLog = slot.querySelector("pre");
  const follow = !existingLog || existingLog.scrollHeight - existingLog.scrollTop - existingLog.clientHeight < 8;
  const focused = slot.contains(document.activeElement);
  const logFocused = existingLog === document.activeElement;
  const card = document.createElement("section");
  card.className = "stage-card run-card";
  const heading = progress.result ? results[progress.result] : "実行中";
  const header = document.createElement("header");
  header.append(dialogText("strong", heading));
  let cancelButton: HTMLButtonElement | undefined;
  if (running) {
    cancelButton = dialogButton(canceling ? "中止中…" : "中止", onCancel);
    cancelButton.disabled = canceling;
    header.append(cancelButton);
  }
  const flow = buildRunFlow(progress, running);
  card.append(header, flow ? renderRunFlow(flow, progress) : dialogText("p", formatRunProgress(progress)));
  if (progress.last_heartbeat) {
    const date = new Date(progress.last_heartbeat);
    card.append(dialogText("p", `最終ハートビート ${date.toLocaleTimeString("ja-JP")}`));
  }
  if (progress.phases.length) {
    const phases = document.createElement("ol");
    for (const [name, state] of progress.phases) {
      phases.append(dialogText("li", `${name}（${state}）`));
    }
    card.append(phases);
  }
  if (progress.error) card.append(dialogText("p", progress.error));
  const log = dialogText("pre", progress.logs.join("\n"));
  log.setAttribute("aria-label", "ランのログ");
  log.tabIndex = 0;
  if (progress.logs.length) card.append(log);
  slot.replaceChildren(card);
  log.scrollTop = follow ? log.scrollHeight : existingLog?.scrollTop ?? 0;
  if (focused) {
    if (logFocused) log.focus({ preventScroll: true });
    else cancelButton?.focus({ preventScroll: true });
  }
}
