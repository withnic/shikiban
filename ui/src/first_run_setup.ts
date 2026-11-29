import type { UpdateNotice } from "./api";
import { updateButton, updateMessage } from "./updates";
import {
  type LaunchResult,
  type SetupCheckReport,
  type SetupItemId,
  type SetupItemState,
  type SetupLogEvent,
  type SetupStateEvent,
  onSetupLog,
  onSetupState,
  setupCancelInstall,
  setupCancelQueued,
  setupCheck,
  setupGetStatus,
  setupInstallItem,
  setupInstallRequired,
  setupLaunchAgent,
  setupSetGitIdentity,
} from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";

export const MAX_SETUP_LOG_LINES = 500;
export const MAX_GIT_IDENTITY_LEN = 200;

export interface FirstRunLifecycleState {
  startupHandled: boolean;
  dialogOpen: boolean;
  latestReport: SetupCheckReport | null;
}

export function createFirstRunLifecycleState(): FirstRunLifecycleState {
  return { startupHandled: false, dialogOpen: false, latestReport: null };
}

/**
 * 起動時や再確認のレポートを受け取り、自動オープンとバナー表示の要否を返す（005 §3.1）。
 * 1 度自動オープンしたら、閉じたあとも同じ起動セッション中は二度と自動で開かない。
 */
export function applyFirstRunReport(
  state: FirstRunLifecycleState,
  report: SetupCheckReport,
): { shouldAutoOpen: boolean; showBanner: boolean } {
  state.latestReport = report;
  const showBanner = report.has_missing_required;
  const shouldAutoOpen = !state.startupHandled && !state.dialogOpen && showBanner;
  state.startupHandled = true;
  return { shouldAutoOpen, showBanner };
}

/**
 * プロジェクト画面の上に出す案内バナーを描画する（005 §3.1）。
 */
export function renderSetupBanner(
  banner: HTMLElement,
  report: SetupCheckReport | null,
  onOpen: () => void,
  state?: SetupStateEvent,
): void {
  const active = state?.installing_item ?? null;
  const label = report?.items.find((row) => row.id === active)?.label;
  const progressText = active !== null
    ? `セットアップ: ${label ?? active} を導入中（あと ${state?.queue.length ?? 0} 件）`
    : state?.finished
      ? `セットアップの導入が終わりました${state.failed ? "。失敗した項目があります" : ""}`
      : "";
  const show = progressText !== "" || report?.has_missing_required === true;
  banner.hidden = !show;
  if (!show) {
    banner.replaceChildren();
    return;
  }
  const text = dialogText("span", progressText || "セットアップが終わっていません");
  text.className = "setup-banner-text";
  const openBtn = dialogButton(progressText || "開く", onOpen);
  openBtn.className = "btn setup-banner-btn";
  banner.replaceChildren(...(progressText ? [openBtn] : [text, openBtn]));
}

/**
 * ログ欄の行配列に 1 行追加し、直近 `maxLines` 行（既定 500 行）に収める（005 §3.3）。
 */
export function appendSetupLogLine(
  lines: readonly string[],
  line: string,
  maxLines = MAX_SETUP_LOG_LINES,
): string[] {
  const next = [...lines, line];
  if (next.length > maxLines) {
    return next.slice(next.length - maxLines);
  }
  return next;
}

/**
 * Git の名前とメールアドレスを 005 §3.5 の規則で検証する。問題なければ空文字を返す。
 */
export function validateGitIdentityInput(name: string, email: string): string {
  const nameErr = validateIdentityCommon(name, "Git の名前");
  if (nameErr) return nameErr;
  const emailErr = validateIdentityCommon(email, "Git のメールアドレス");
  if (emailErr) return emailErr;
  const trimmedEmail = email.trim();
  const atIndex = trimmedEmail.indexOf("@");
  if (
    atIndex <= 0 ||
    atIndex === trimmedEmail.length - 1 ||
    trimmedEmail.indexOf("@", atIndex + 1) !== -1
  ) {
    return "メールアドレスは @ を 1 つだけ含み、その前後が空でない形式で入力してください";
  }
  return "";
}

function validateIdentityCommon(raw: string, label: string): string {
  if (/[\0\r\n]/u.test(raw)) {
    return `${label}に改行や NUL 文字を含めることはできません`;
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return `${label}を入力してください`;
  }
  if (Array.from(trimmed).length > MAX_GIT_IDENTITY_LEN) {
    return `${label}は ${MAX_GIT_IDENTITY_LEN} 文字以内で入力してください`;
  }
  return "";
}

/**
 * エージェント行の `SetupItemId` をエージェント ID に変換する。エージェント行以外は `null`。
 */
export function getSetupAgentId(itemId: SetupItemId): string | null {
  switch (itemId) {
    case "agent_claude":
      return "claude";
    case "agent_codex":
      return "codex";
    case "agent_antigravity":
      return "antigravity";
    case "agent_gemini":
      return "gemini";
    default:
      return null;
  }
}

/**
 * 「足りない必須の項目をまとめて入れる」で自動導入する対象項目を返す（005 §3.3）。
 */
export function getInstallableMissingRequiredItems(report: SetupCheckReport): SetupItemId[] {
  return report.items
    .filter(
      (item) =>
        item.requirement === "required" &&
        item.id !== "git_identity" &&
        (item.status === "missing" || item.status === "failed"),
    )
    .map((item) => item.id);
}

/**
 * 各行の状態表示ラベルを返す（005 §3.2）。
 */
export function formatSetupItemStatusLabel(item: SetupItemState): string {
  switch (item.status) {
    case "ok":
      return item.id === "git_identity" ? "設定済み" : "OK";
    case "missing":
      return item.id === "git_identity" ? "未設定" : "未導入";
    case "installing":
      return "導入中…";
    case "queued":
      return "待機中";
    case "failed":
      return "失敗";
    case "unavailable":
      return "利用不可";
  }
}

export function describeRequiredInstall(report: SetupCheckReport): string[] {
  const targets = getInstallableMissingRequiredItems(report);
  if (targets.length) {
    return [`${report.items.filter((item) => targets.includes(item.id)).map((item) => item.label).join("・")} を入れます`];
  }
  if (!report.has_missing_required) return ["必須の項目はそろっています"];
  const reasons: string[] = [];
  if (!report.has_enabled_agent) {
    reasons.push("エージェントは、下の『AI エージェント』の行から選んで入れてください");
  }
  if (report.items.some((item) => item.id === "git_identity" && item.status !== "ok")) {
    reasons.push("Git の名前とメールアドレスは、入力欄から保存してください");
  }
  if (report.items.some((item) => item.requirement === "required" && (item.status === "queued" || item.status === "installing"))) {
    reasons.push("自動で入れる必須の項目は導入中か待機中です");
  }
  return reasons.length ? reasons : ["自動で入れられる必須の項目がありません"];
}

function describeSetupChanges(before: SetupCheckReport | null, after: SetupCheckReport): string[] {
  const pending = (status: SetupItemState["status"] | undefined) => status === "installing" || status === "queued";
  const changes = after.items.flatMap((item) => {
    const old = before?.items.find((row) => row.id === item.id);
    if (pending(item.status)) return [];
    if (old?.status === item.status && old.path === item.path && old.detail === item.detail && old.enabled === item.enabled) return [];
    return [item.status === "ok" && item.id !== "git_identity"
      ? `${item.label} が見つかりました`
      : `${item.label}（${formatSetupItemStatusLabel(item)}）`];
  });
  for (const old of before?.items ?? []) {
    if (!pending(old.status) && !after.items.some((item) => item.id === old.id)) {
      changes.push(`${old.label} が確認対象から外れました`);
    }
  }
  return changes;
}

export interface FirstRunSetupDialogOptions {
  initialState?: SetupStateEvent | null;
  requiredReifuUpdate?: () => UpdateNotice | null;
  updateBlockReason?: () => string;
  onUpdateReifu?: (version: string) => Promise<string>;
  onStateChange?: (state: SetupStateEvent) => void;
  now?: () => number;
  onAgentLaunched?: (result: LaunchResult) => void;
  onClose?: () => void;
}

export function showFirstRunSetupDialog(
  options: FirstRunSetupDialogOptions = {},
): HTMLDialogElement {
  const existing = document.getElementById("first-run-setup-dialog");
  if (existing !== null) {
    return existing as HTMLDialogElement;
  }

  const dialog = openDialog("セットアップ");
  dialog.id = "first-run-setup-dialog";
  dialog.className = "workflow-dialog setup-dialog";

  let state = options.initialState ?? null;
  let report = state?.report ?? null;
  let checking = true;
  let cancellingItem: SetupItemId | null = null;
  let savingGitIdentity = false;
  let editingGitIdentity = false;
  let launchingAgentId: string | null = null;
  let statusNotice = "";
  let batchNotice = "";
  let checkNotice = "";
  let updateNotice = "";
  let previousCheck: SetupCheckReport | null = null;
  let errorMessage = "";
  let gitNameDraft = report?.git_identity_name ?? "";
  let gitEmailDraft = report?.git_identity_email ?? "you@example.com";
  let gitDraftEdited = false;
  let gitFormError = "";
  let logs: SetupLogEvent[] = state?.logs ?? [];
  let closed = false;
  const now = options.now ?? Date.now;
  const unlisteners: (() => void)[] = [];

  const logPre = document.createElement("pre");
  logPre.className = "setup-log";
  logPre.setAttribute("aria-label", "導入ログ");

  let elapsedElement: HTMLElement | null = null;
  let lastLineElement: HTMLElement | null = null;

  function syncProgress(): void {
    const active = state?.installing_item;
    const progress = active ? state?.progress[active] : undefined;
    if (elapsedElement && progress) {
      const seconds = Math.max(0, Math.floor((now() - progress.started_at_ms) / 1000));
      elapsedElement.textContent = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
    }
    if (lastLineElement && active) {
      const previous = progress?.last_line ?? "";
      const newer = logs.slice().reverse().find((log) => log.item === active && log.revision > (state?.revision ?? 0));
      lastLineElement.textContent = newer?.line ?? previous;
      lastLineElement.hidden = !lastLineElement.textContent;
    }
  }

  const timer = setInterval(syncProgress, 1000);
  dialog.addEventListener("updates-changed", () => render());

  dialog.addEventListener(
    "close",
    () => {
      closed = true;
      clearInterval(timer);
      for (const unlisten of unlisteners) {
        unlisten();
      }
      unlisteners.length = 0;
      options.onClose?.();
    },
    { once: true },
  );

  function syncLogElement(): void {
    logPre.textContent = logs.map((log) => log.line).join("\n");
    logPre.scrollTop = logPre.scrollHeight;
    syncProgress();
  }

  function applyStateEvent(event: SetupStateEvent): void {
    if (state !== null && event.revision <= state.revision) return;
    if (event.installing_item !== state?.installing_item) cancellingItem = null;
    if (event.finished) batchNotice = "";
    logs = [...event.logs, ...logs.filter((log) => log.revision > event.revision)]
      .slice(-MAX_SETUP_LOG_LINES);
    state = event;
    report = event.report;
    if (!gitDraftEdited && !editingGitIdentity) {
      gitNameDraft = report.git_identity_name ?? "";
      gitEmailDraft = report.git_identity_email ?? "you@example.com";
    }
    options.onStateChange?.(event);
    render();
  }

  async function runRecheck(showResult = true): Promise<void> {
    if (checking) return;
    const before = previousCheck ?? report;
    checking = true;
    errorMessage = "";
    render();
    try {
      const next = await setupCheck();
      if (!closed) {
        applyStateEvent(next);
        if (showResult) {
          const changes = describeSetupChanges(before, next.report);
          const time = new Date(now());
          const hhmm = [time.getHours(), time.getMinutes()].map((value) => String(value).padStart(2, "0")).join(":");
          checkNotice = `確認しました（${hhmm}） ${changes.join("、") || "変わった項目はありません"}`;
        }
        previousCheck = next.report;
      }
    } catch (error) {
      if (!closed) errorMessage = formatError(error).text;
    } finally {
      checking = false;
      if (!closed) render();
    }
  }

  async function runAction(action: () => Promise<unknown>): Promise<void> {
    errorMessage = "";
    render();
    try {
      await action();
    } catch (error) {
      if (!closed) {
        errorMessage = formatError(error).text;
        render();
      }
    }
  }

  async function runCancel(): Promise<void> {
    const active = state?.installing_item;
    if (!active || cancellingItem === active) return;
    cancellingItem = active;
    await runAction(async () => {
      try {
        if (!(await setupCancelInstall())) cancellingItem = null;
      } catch (error) {
        cancellingItem = null;
        throw error;
      } finally {
        if (!closed) render();
      }
    });
  }

  function stopEditing(): void {
    editingGitIdentity = false;
    gitDraftEdited = false;
    gitFormError = "";
    gitNameDraft = report?.git_identity_name ?? "";
    gitEmailDraft = report?.git_identity_email ?? "you@example.com";
    render();
  }

  async function runSetGitIdentity(): Promise<void> {
    if (savingGitIdentity) return;
    const validation = validateGitIdentityInput(gitNameDraft, gitEmailDraft);
    if (validation) {
      gitFormError = validation;
      render();
      return;
    }
    if (gitNameDraft.trim() === report?.git_identity_name && gitEmailDraft.trim() === report.git_identity_email) {
      stopEditing();
      return;
    }
    gitFormError = "";
    errorMessage = "";
    savingGitIdentity = true;
    render();
    try {
      const next = await setupSetGitIdentity(gitNameDraft, gitEmailDraft);
      if (!closed) {
        applyStateEvent(next);
        stopEditing();
      }
    } catch (error) {
      if (!closed) {
        gitFormError = formatError(error).text;
      }
    } finally {
      savingGitIdentity = false;
      if (!closed) render();
    }
  }

  async function runLaunchAgent(agentId: string): Promise<void> {
    if (launchingAgentId !== null) return;
    launchingAgentId = agentId;
    errorMessage = "";
    render();
    try {
      const result = await setupLaunchAgent(agentId);
      if (!closed) {
        statusNotice = `${result.name} をターミナルで起動しました（${result.cwd}）`;
        options.onAgentLaunched?.(result);
      }
    } catch (error) {
      if (!closed) {
        errorMessage = formatError(error).text;
      }
    } finally {
      launchingAgentId = null;
      if (!closed) render();
    }
  }

  function renderItemRow(item: SetupItemState): HTMLLIElement {
    const row = document.createElement("li");
    row.className = `setup-row setup-row-${item.status}`;
    row.setAttribute("data-item-id", item.id);
    row.setAttribute("data-status", item.status);

    const head = document.createElement("div");
    head.className = "setup-row-head";

    const titleGroup = document.createElement("div");
    titleGroup.className = "setup-row-title-group";

    const labelEl = dialogText("span", item.label);
    labelEl.className = "setup-row-label";
    titleGroup.append(labelEl);

    if (item.presets.length > 0) {
      const presetsBadge = dialogText("span", `プリセット: ${item.presets.join(" / ")}`);
      presetsBadge.className = "badge setup-preset-badge";
      titleGroup.append(presetsBadge);
    }

    if (item.requirement === "required_any_agent" && !item.enabled) {
      const disabledBadge = dialogText("span", "設定で無効");
      disabledBadge.className = "badge badge-link";
      titleGroup.append(disabledBadge);
    }

    const requiredUpdate = item.id === "reifu" && item.status === "ok"
      ? options.requiredReifuUpdate?.() : null;
    const statusBadge = dialogText("span", requiredUpdate
      ? updateMessage("reifu", requiredUpdate) : formatSetupItemStatusLabel(item));
    statusBadge.className = `badge setup-status-badge setup-status-${item.status}`;
    titleGroup.append(statusBadge);

    const actions = document.createElement("div");
    actions.className = "setup-row-actions";

    const agentId = getSetupAgentId(item.id);

    if (requiredUpdate) {
      const reason = options.updateBlockReason?.() ?? "";
      actions.append(updateButton("reifu", reason, () => {
        if (!options.onUpdateReifu) return;
        updateNotice = "";
        errorMessage = "";
        void options.onUpdateReifu(requiredUpdate.version).then((message) => {
          updateNotice = message;
        }).catch((error) => {
          errorMessage = formatError(error).text;
        }).finally(() => { if (!closed) render(); });
      }));
      if (reason) actions.append(dialogText("span", reason));
    } else if (item.id === "git_identity") {
      if (item.status === "ok" && !editingGitIdentity) {
        const edit = dialogButton("変更", () => {
          gitNameDraft = report?.git_identity_name ?? "";
          gitEmailDraft = report?.git_identity_email ?? "you@example.com";
          editingGitIdentity = true;
          render();
        });
        edit.setAttribute("data-action", "edit-git-identity");
        actions.append(edit);
      }
    } else if (agentId !== null && item.status === "ok") {
      const launchBtn = dialogButton("ターミナルで起動", () => {
        void runLaunchAgent(agentId);
      });
      launchBtn.setAttribute("data-action", "launch-agent");
      launchBtn.disabled = launchingAgentId !== null;
      actions.append(launchBtn);
    } else if (item.status === "queued") {
      const remove = dialogButton("取り消す", () => {
        void runAction(() => setupCancelQueued(item.id));
      });
      remove.setAttribute("data-action", "cancel-queued");
      actions.append(remove);
    } else if (item.status === "missing" || item.status === "failed" || item.status === "unavailable") {
      const installBtn = dialogButton("入れる", () => {
        void runAction(() => setupInstallItem(item.id));
      });
      installBtn.setAttribute("data-action", "install");
      installBtn.disabled = item.status === "unavailable";
      actions.append(installBtn);
    }

    if (item.status === "installing") {
      elapsedElement = dialogText("span", "");
      elapsedElement.className = "setup-elapsed";
      titleGroup.append(elapsedElement);
    }

    head.append(titleGroup, actions);
    row.append(head);

    if (item.status === "installing") {
      lastLineElement = dialogText("div", "");
      lastLineElement.className = "setup-last-line";
      row.append(lastLineElement);
      if (item.id !== "reifu" && item.id !== "agent_gemini") {
        row.append(dialogText("p", "winget は、ダウンロード中に何も表示しないことがあります。初めて使うときは、パッケージの一覧の更新で数分かかることがあります"));
      }
    }

    if (item.status === "ok" && item.path !== null) {
      const pathEl = dialogText("div", item.path);
      pathEl.className = "setup-row-path";
      row.append(pathEl);
    }

    if (item.detail !== null) {
      const detailEl = dialogText("div", item.detail);
      detailEl.className = "setup-row-detail";
      row.append(detailEl);
    }

    if (item.id === "agent_gemini") {
      const hint = dialogText("p", "API キー（GEMINI_API_KEY など）で使う人向けです。Google アカウントでのログインには Antigravity を使ってください。");
      hint.className = "setup-hint";
      row.append(hint);
    }

    if (item.reason !== null) {
      const reasonEl = dialogText("p", item.reason);
      reasonEl.className = "setup-row-reason";
      row.append(reasonEl);
    }

    if (item.id === "git_identity" && (item.status !== "ok" || editingGitIdentity)) {
      const form = document.createElement("div");
      form.className = "setup-git-form";

      const nameInput = document.createElement("input");
      nameInput.type = "text";
      nameInput.placeholder = "your-name";
      nameInput.value = gitNameDraft;
      nameInput.maxLength = MAX_GIT_IDENTITY_LEN;
      nameInput.disabled = savingGitIdentity || item.status === "unavailable";
      nameInput.setAttribute("data-field", "git-name");
      nameInput.addEventListener("input", () => {
        gitDraftEdited = true;
        gitNameDraft = nameInput.value;
      });

      const emailInput = document.createElement("input");
      emailInput.type = "email";
      emailInput.value = gitEmailDraft;
      emailInput.maxLength = MAX_GIT_IDENTITY_LEN;
      emailInput.disabled = savingGitIdentity || item.status === "unavailable";
      emailInput.setAttribute("data-field", "git-email");
      emailInput.addEventListener("input", () => {
        gitDraftEdited = true;
        gitEmailDraft = emailInput.value;
      });

      const emailHint = dialogText("p", "メールアドレスと名前はコミットに記録され、push すると公開されます。気をつけてください。メールアドレスは、you@example.com のような例示用のアドレスか、GitHub の noreply アドレス（GitHub の Settings → Emails で確かめられます）がおすすめです。");
      emailHint.className = "setup-hint";

      const saveBtn = dialogButton("設定", () => {
        void runSetGitIdentity();
      }, true);
      saveBtn.setAttribute("data-action", "set-git-identity");
      saveBtn.disabled = savingGitIdentity || item.status === "unavailable";

      form.append(
        dialogField("名前（user.name）", nameInput),
        dialogField("メールアドレス（user.email）", emailInput),
        emailHint,
        saveBtn,
      );

      form.append(dialogText("p", "これから作るコミットに使われます。今までのコミットは変わりません"));
      if (editingGitIdentity) {
        const stop = dialogButton("やめる", stopEditing);
        stop.setAttribute("data-action", "cancel-git-edit");
        stop.disabled = savingGitIdentity;
        form.append(stop);
      }

      if (gitFormError) {
        const formErrEl = dialogText("p", gitFormError);
        formErrEl.className = "setup-row-reason";
        formErrEl.setAttribute("role", "alert");
        form.append(formErrEl);
      }

      row.append(form);
    }

    return row;
  }

  function render(): void {
    const active = state?.installing_item ?? null;
    elapsedElement = null;
    lastLineElement = null;
    const children: HTMLElement[] = [dialogText("h2", "セットアップ")];

    const uacNote = dialogText(
      "p",
      "winget のインストーラーが管理者の権限を求めると、Windows の確認の画面が出ます（shikiban は昇格しません）。",
    );
    uacNote.className = "setup-note";

    const loginNote = dialogText(
      "p",
      "ログインが必要なエージェントは、導入後に一度起動してログインしてください。ログインしたかどうかは shikiban からは分かりません。",
    );
    loginNote.className = "setup-note";

    children.push(uacNote, loginNote);

    // 上部アクションバー
    const toolbar = document.createElement("div");
    toolbar.className = "setup-toolbar";

    const missingInstallable =
      report !== null ? getInstallableMissingRequiredItems(report) : [];
    const installAllBtn = dialogButton(
      "足りない必須の項目をまとめて入れる",
      () => {
        if (report) batchNotice = describeRequiredInstall(report)[0] ?? "";
        void runAction(setupInstallRequired);
      },
      true,
    );
    installAllBtn.setAttribute("data-action", "install-required");
    installAllBtn.disabled = missingInstallable.length === 0;

    const recheckBtn = dialogButton(checking ? "確認中…" : "再確認", () => {
      void runRecheck();
    });
    recheckBtn.setAttribute("data-action", "recheck");
    recheckBtn.disabled = checking;

    toolbar.append(installAllBtn, recheckBtn);

    if (active) {
      const cancelling = cancellingItem === active || state?.cancelling;
      const cancelBtn = dialogButton(cancelling ? "中止中…" : "中止", () => {
        void runCancel();
      });
      cancelBtn.className = "btn btn-danger";
      cancelBtn.setAttribute("data-action", "cancel");
      cancelBtn.disabled = Boolean(cancelling);
      toolbar.append(cancelBtn);
    }

    children.push(toolbar);
    if (report) {
      const explanations = describeRequiredInstall(report);
      if (batchNotice && !explanations.includes(batchNotice)) explanations.unshift(batchNotice);
      for (const reason of explanations) {
        const hint = dialogText("p", reason);
        hint.className = "setup-hint";
        children.push(hint);
      }
    }
    for (const text of [checkNotice, updateNotice]) {
      if (!text) continue;
      const notice = dialogText("p", text);
      notice.setAttribute("role", "status");
      children.push(notice);
    }

    if (report?.background_installer_notice) {
      const notice = dialogText("p", report.background_installer_notice);
      notice.setAttribute("role", "status");
      children.push(notice);
    }

    if (statusNotice) {
      const noticeEl = dialogText("p", statusNotice);
      noticeEl.className = "setup-status-notice";
      noticeEl.setAttribute("role", "status");
      children.push(noticeEl);
    }

    if (errorMessage) {
      const errEl = dialogText("pre", errorMessage);
      errEl.setAttribute("role", "alert");
      children.push(errEl);
    }

    const logSection = document.createElement("section");
    logSection.className = "setup-log-section";
    logSection.append(dialogText("h3", "ログ"), logPre);
    logSection.hidden = active === null && logs.length === 0;
    children.push(logSection);

    const itemSections = document.createElement("div");
    itemSections.className = "setup-items";
    const previousScroll = dialog.querySelector<HTMLElement>(".setup-items")?.scrollTop ?? 0;
    children.push(itemSections);
    if (report === null) {
      itemSections.append(dialogText("p", checking ? "環境を確認しています…" : "確認結果がありません"));
    } else {
      const requiredCore = report.items.filter((item) => item.requirement === "required");
      const requiredAgents = report.items.filter(
        (item) => item.requirement === "required_any_agent",
      );
      const optionalItems = report.items.filter((item) => item.requirement === "optional");

      const requiredSection = document.createElement("section");
      requiredSection.className = "setup-section";
      requiredSection.append(dialogText("h3", "必須"));

      const coreList = document.createElement("ul");
      coreList.className = "setup-list";
      coreList.append(...requiredCore.map(renderItemRow));
      requiredSection.append(coreList);

      const agentHeading = dialogText("h4", "AI エージェント（有効なもののうち 1 つ以上）");
      agentHeading.className = "setup-subheading";
      requiredSection.append(agentHeading);

      const agentList = document.createElement("ul");
      agentList.className = "setup-list";
      agentList.append(...requiredAgents.map(renderItemRow));
      requiredSection.append(agentList);

      itemSections.append(requiredSection);

      const optionalSection = document.createElement("section");
      optionalSection.className = "setup-section";
      optionalSection.append(dialogText("h3", "使うプリセットに応じて"));

      const optionalNote = dialogText(
        "p",
        "作るアプリのプリセットに合わせて入れてください。minimal プリセットは何も要りません。",
      );
      optionalNote.className = "setup-hint";
      optionalSection.append(optionalNote);

      const optionalList = document.createElement("ul");
      optionalList.className = "setup-list";
      optionalList.append(...optionalItems.map(renderItemRow));
      optionalSection.append(optionalList);

      itemSections.append(optionalSection);
    }

    const footer = document.createElement("footer");
    const closeBtn = dialogButton("閉じる", () => dialog.close());
    closeBtn.setAttribute("data-action", "close");
    footer.append(closeBtn);
    children.push(footer);

    const focused = document.activeElement?.getAttribute("data-field");
    dialog.replaceChildren(...children);
    if (focused) dialog.querySelector<HTMLInputElement>(`[data-field="${focused}"]`)?.focus({ preventScroll: true });
    itemSections.scrollTop = previousScroll;
    syncLogElement();
  }

  render();

  void Promise.all([
    onSetupState((event) => {
      if (!closed) {
        applyStateEvent(event);
      }
    }),
    onSetupLog((event) => {
      if (!closed && event.revision > (state?.revision ?? 0)) {
        logs = [...logs.filter((log) => log.revision !== event.revision), event]
          .sort((a, b) => a.revision - b.revision).slice(-MAX_SETUP_LOG_LINES);
        syncLogElement();
      }
    }),
  ])
    .then(async ([unlistenState, unlistenLog]) => {
      if (closed) {
        unlistenState();
        unlistenLog();
        return;
      }
      unlisteners.push(unlistenState, unlistenLog);
      const cached = await setupGetStatus();
      if (closed) return;
      if (cached) applyStateEvent(cached);
      checking = false;
      if (!state?.installing_item) {
        await runRecheck(false);
      } else {
        render();
      }
    })
    .catch((error: unknown) => {
      if (!closed) {
        checking = false;
        errorMessage = formatError(error).text;
        render();
      }
    });

  return dialog;
}
