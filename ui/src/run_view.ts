import { startWithNetworkCheck } from "./run_checks";
import { type AgentStatus, type RunDefaults, type RunUpdate, type RunnerStatus } from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";

export function agentChoices(agents: readonly AgentStatus[], preferred: string) {
  const available = agents.filter((agent) => agent.available);
  return {
    options: agents.map(({ name, available }) => ({
      value: name,
      label: available ? name : `${name}（利用不可）`,
      disabled: !available,
    })),
    selected: available.find((agent) => agent.name === preferred)?.name ?? available[0]?.name ?? "",
  };
}

function agentSelect(agents: readonly AgentStatus[], preferred: string): HTMLSelectElement {
  const select = document.createElement("select");
  const choices = agentChoices(agents, preferred);
  for (const choice of choices.options) {
    const option = new Option(choice.label, choice.value);
    option.disabled = choice.disabled;
    select.add(option);
  }
  select.value = choices.selected;
  return select;
}

type RunPhaseMode = "resume" | "skip_completed";

export function defaultRunPhaseMode(
  { latest_run: latest, pending_phases: pending }: Pick<RunnerStatus, "latest_run" | "pending_phases">,
): RunPhaseMode | null {
  if (!latest) return null;
  // 段階の resume_recommended（core の is_interrupted_run）と同じく、completed でも完了数が足りなければ再開を選ぶ。
  if (latest.status !== "completed" || latest.completed < latest.total) return "resume";
  if (latest.total > 0 && pending?.length) return "skip_completed";
  return null;
}

export function bindRunPhaseSelection(
  resume: Pick<HTMLInputElement, "checked" | "addEventListener">,
  skipCompleted: Pick<HTMLInputElement, "checked" | "addEventListener">,
  mode: RunPhaseMode | null,
): void {
  resume.checked = mode === "resume";
  skipCompleted.checked = mode === "skip_completed";
  resume.addEventListener("change", () => {
    if (resume.checked) skipCompleted.checked = false;
  });
  skipCompleted.addEventListener("change", () => {
    if (skipCompleted.checked) resume.checked = false;
  });
}

export interface RunStartChoice {
  implementer: string;
  mode: string;
  reviewer: string;
  allowDirty: boolean;
  confirmDirty: boolean;
}

/** 「run 開始」を押せない理由。押せるときは空文字。 */
export function runStartBlocker(choice: RunStartChoice): string {
  if (!choice.implementer) return "利用可能な実装担当がいません。";
  if (choice.mode === "other") {
    if (!choice.reviewer) return "別のレビュー担当を選んでください。";
    if (choice.reviewer === choice.implementer) {
      return "レビュー担当が実装担当と同じです。「実装担当と同じ」にするか、別の担当を選んでください。";
    }
  }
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
  mode.value = defaults.no_review ? "none"
    : !defaults.reviewer || defaults.reviewer === defaults.implementer ? "same" : "other";

  const resume = checkbox(false);
  const skipCompleted = checkbox(false);
  bindRunPhaseSelection(resume, skipCompleted, defaultRunPhaseMode(runner));
  const allowDirty = checkbox(false);
  const confirmDirty = checkbox(false);
  const notify = checkbox(defaults.notify);
  const reviewerField = dialogField("別のレビュー担当", reviewer);
  const confirmation = dialogField("未コミットの変更がある状態で実行することを確認しました", confirmDirty);
  const message = dialogText("pre", "");
  message.setAttribute("role", "alert");
  const blocker = dialogText("p", "");
  blocker.className = "run-start-blocker";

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
      skip_completed: skipCompleted.checked,
      allow_dirty: allowDirty.checked,
      notify: notify.checked,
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
    confirmation.hidden = !allowDirty.checked;
    if (!allowDirty.checked) confirmDirty.checked = false;
    const reason = runStartBlocker({
      implementer: implementer.value,
      mode: mode.value,
      reviewer: reviewer.value,
      allowDirty: allowDirty.checked,
      confirmDirty: confirmDirty.checked,
    });
    blocker.textContent = reason;
    blocker.hidden = reason === "";
    start.disabled = starting || reason !== "";
    cancel.disabled = starting;
  }

  implementer.addEventListener("change", () => {
    mode.value = reviewModeAfterImplementerChange(mode.value, implementer.value, reviewer.value);
  });
  dialog.addEventListener("change", update);
  dialog.addEventListener("cancel", (event) => { if (starting) event.preventDefault(); });
  const footer = document.createElement("footer");
  footer.append(cancel, start);
  dialog.append(
    dialogText("h2", "run 開始"),
    dialogField("実装担当", implementer),
    dialogField("レビュー担当", mode),
    reviewerField,
    dialogField("前回の続きから再開（--resume）", resume),
    ...(runner.pending_phases == null ? [] : [
      dialogField("完了済みのフェーズを飛ばす（--skip-completed）", skipCompleted),
    ]),
    dialogField("未コミットの変更を許可（--allow-dirty）", allowDirty),
    confirmation,
    dialogField("通知（--notify）", notify),
    blocker,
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

export function formatRunProgress(progress: RunUpdate["progress"]): string {
  return [
    progress.phase_total ? `フェーズ ${progress.phase_index} / ${progress.phase_total}` : "",
    progress.phase,
    progress.step,
    progress.agent,
    `${Math.floor(progress.elapsed_ms / 1000)} 秒`,
  ].filter(Boolean).join(" · ");
}

export function renderRunView(
  slot: HTMLElement,
  update: RunUpdate | undefined,
  canceling: boolean,
  onCancel: () => void,
): void {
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
  card.append(header, dialogText("p", formatRunProgress(progress)));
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
