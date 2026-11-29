import {
  type LaunchResult,
  type SetupCheckReport,
  type SetupItemId,
  type SetupItemState,
  type SetupStateEvent,
  onSetupLog,
  onSetupState,
  setupCancelInstall,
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
): void {
  const show = report !== null && report.has_missing_required;
  banner.hidden = !show;
  if (!show) {
    banner.replaceChildren();
    return;
  }
  const text = dialogText("span", "セットアップが終わっていません");
  text.className = "setup-banner-text";
  const openBtn = dialogButton("開く", onOpen);
  openBtn.className = "btn setup-banner-btn";
  banner.replaceChildren(text, openBtn);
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
    case "failed":
      return "失敗";
    case "unavailable":
      return "利用不可";
  }
}

export interface FirstRunSetupDialogOptions {
  initialState?: SetupStateEvent | null;
  onReportChange?: (report: SetupCheckReport) => void;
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

  let report: SetupCheckReport | null = options.initialState?.report ?? null;
  let installingItem: SetupItemId | null = options.initialState?.installing_item ?? null;
  let batchRunning = options.initialState?.batch_running ?? false;
  let checking = !batchRunning && installingItem === null;
  let cancelling = false;
  let savingGitIdentity = false;
  let launchingAgentId: string | null = null;
  let statusNotice = "";
  let errorMessage = "";
  let gitNameDraft = report?.git_identity_name ?? "";
  let gitEmailDraft = report?.git_identity_email ?? "";
  let gitFormError = "";
  let logLines: string[] = [];
  let closed = false;

  const unlisteners: (() => void)[] = [];

  const logPre = document.createElement("pre");
  logPre.className = "setup-log";
  logPre.setAttribute("aria-label", "導入ログ");

  const isBusyInstalling = () => installingItem !== null || batchRunning;

  dialog.addEventListener("cancel", (event) => {
    if (isBusyInstalling()) {
      event.preventDefault();
    }
  });

  dialog.addEventListener(
    "close",
    () => {
      closed = true;
      for (const unlisten of unlisteners) {
        unlisten();
      }
      unlisteners.length = 0;
      options.onClose?.();
    },
    { once: true },
  );

  function syncLogElement(): void {
    logPre.textContent = logLines.join("\n");
    logPre.scrollTop = logPre.scrollHeight;
  }

  function applyReport(nextReport: SetupCheckReport): void {
    report = nextReport;
    if (!gitNameDraft && nextReport.git_identity_name) {
      gitNameDraft = nextReport.git_identity_name;
    }
    if (!gitEmailDraft && nextReport.git_identity_email) {
      gitEmailDraft = nextReport.git_identity_email;
    }
    options.onReportChange?.(nextReport);
  }

  function applyStateEvent(event: SetupStateEvent): void {
    installingItem = event.installing_item;
    batchRunning = event.batch_running;
    if (!isBusyInstalling()) {
      cancelling = false;
    }
    applyReport(event.report);
    render();
  }

  async function runRecheck(): Promise<void> {
    if (isBusyInstalling() || checking) return;
    checking = true;
    errorMessage = "";
    statusNotice = "";
    render();
    try {
      const next = await setupCheck();
      if (!closed) {
        applyReport(next);
      }
    } catch (error) {
      if (!closed) {
        errorMessage = formatError(error).text;
      }
    } finally {
      checking = false;
      if (!closed) render();
    }
  }

  async function runInstallSingle(itemId: SetupItemId): Promise<void> {
    if (isBusyInstalling() || checking) return;
    installingItem = itemId;
    batchRunning = false;
    cancelling = false;
    errorMessage = "";
    statusNotice = "";
    render();
    try {
      const outcome = await setupInstallItem(itemId);
      if (!closed) {
        installingItem = null;
        batchRunning = false;
        cancelling = false;
        applyReport(outcome.report);
      }
    } catch (error) {
      if (!closed) {
        installingItem = null;
        batchRunning = false;
        cancelling = false;
        errorMessage = formatError(error).text;
      }
    } finally {
      if (!closed) render();
    }
  }

  async function runInstallRequired(): Promise<void> {
    if (isBusyInstalling() || checking) return;
    batchRunning = true;
    cancelling = false;
    errorMessage = "";
    statusNotice = "";
    render();
    try {
      const next = await setupInstallRequired();
      if (!closed) {
        installingItem = null;
        batchRunning = false;
        cancelling = false;
        applyReport(next);
      }
    } catch (error) {
      if (!closed) {
        installingItem = null;
        batchRunning = false;
        cancelling = false;
        errorMessage = formatError(error).text;
      }
    } finally {
      if (!closed) render();
    }
  }

  async function runCancel(): Promise<void> {
    if (!isBusyInstalling() || cancelling) return;
    cancelling = true;
    statusNotice =
      "中止を要求しました（winget が起動したインストーラーは止まらないことがあります）";
    render();
    try {
      if (!(await setupCancelInstall())) {
        cancelling = false;
        statusNotice = "";
      }
    } catch (error) {
      if (!closed) {
        cancelling = false;
        statusNotice = "";
        errorMessage = formatError(error).text;
      }
    } finally {
      if (!closed) render();
    }
  }

  async function runSetGitIdentity(): Promise<void> {
    if (isBusyInstalling() || checking || savingGitIdentity) return;
    const validation = validateGitIdentityInput(gitNameDraft, gitEmailDraft);
    if (validation) {
      gitFormError = validation;
      render();
      return;
    }
    gitFormError = "";
    errorMessage = "";
    savingGitIdentity = true;
    render();
    try {
      const next = await setupSetGitIdentity(gitNameDraft, gitEmailDraft);
      if (!closed) {
        applyReport(next);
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
    if (isBusyInstalling() || checking || launchingAgentId !== null) return;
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

    const statusBadge = dialogText("span", formatSetupItemStatusLabel(item));
    statusBadge.className = `badge setup-status-badge setup-status-${item.status}`;
    titleGroup.append(statusBadge);

    const actions = document.createElement("div");
    actions.className = "setup-row-actions";

    const agentId = getSetupAgentId(item.id);
    const busy = isBusyInstalling() || checking;

    if (item.id === "git_identity") {
      // フォームを下部に表示するため行頭ボタンなし
    } else if (agentId !== null && item.status === "ok") {
      const launchBtn = dialogButton("ターミナルで起動", () => {
        void runLaunchAgent(agentId);
      });
      launchBtn.setAttribute("data-action", "launch-agent");
      launchBtn.disabled = busy || launchingAgentId !== null;
      actions.append(launchBtn);
    } else if (item.status !== "ok") {
      const installBtn = dialogButton(
        item.status === "installing" ? "導入中…" : "入れる",
        () => {
          void runInstallSingle(item.id);
        },
      );
      installBtn.setAttribute("data-action", "install");
      installBtn.disabled = busy || item.status === "unavailable";
      actions.append(installBtn);
    }

    head.append(titleGroup, actions);
    row.append(head);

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

    if (item.id === "git_identity" && item.status !== "ok") {
      const form = document.createElement("div");
      form.className = "setup-git-form";

      const nameInput = document.createElement("input");
      nameInput.type = "text";
      nameInput.value = gitNameDraft;
      nameInput.maxLength = MAX_GIT_IDENTITY_LEN;
      nameInput.disabled = busy || savingGitIdentity || item.status === "unavailable";
      nameInput.setAttribute("data-field", "git-name");
      nameInput.addEventListener("input", () => {
        gitNameDraft = nameInput.value;
      });

      const emailInput = document.createElement("input");
      emailInput.type = "email";
      emailInput.value = gitEmailDraft;
      emailInput.maxLength = MAX_GIT_IDENTITY_LEN;
      emailInput.disabled = busy || savingGitIdentity || item.status === "unavailable";
      emailInput.setAttribute("data-field", "git-email");
      emailInput.addEventListener("input", () => {
        gitEmailDraft = emailInput.value;
      });

      const emailHint = dialogText("p", "GitHub の noreply アドレスでもかまいません");
      emailHint.className = "setup-hint";

      const saveBtn = dialogButton("設定", () => {
        void runSetGitIdentity();
      }, true);
      saveBtn.setAttribute("data-action", "set-git-identity");
      saveBtn.disabled = busy || savingGitIdentity || item.status === "unavailable";

      form.append(
        dialogField("名前（user.name）", nameInput),
        dialogField("メールアドレス（user.email）", emailInput),
        emailHint,
        saveBtn,
      );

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
    const busy = isBusyInstalling();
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
        void runInstallRequired();
      },
      true,
    );
    installAllBtn.setAttribute("data-action", "install-required");
    installAllBtn.disabled = busy || checking || missingInstallable.length === 0;

    const recheckBtn = dialogButton("再確認", () => {
      void runRecheck();
    });
    recheckBtn.setAttribute("data-action", "recheck");
    recheckBtn.disabled = busy || checking;

    toolbar.append(installAllBtn, recheckBtn);

    if (busy) {
      const cancelBtn = dialogButton(cancelling ? "中止中…" : "中止", () => {
        void runCancel();
      });
      cancelBtn.className = "btn btn-danger";
      cancelBtn.setAttribute("data-action", "cancel");
      cancelBtn.disabled = cancelling;
      toolbar.append(cancelBtn);
    }

    children.push(toolbar);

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

    if (report === null) {
      children.push(dialogText("p", checking ? "環境を確認しています…" : "確認結果がありません"));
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

      children.push(requiredSection);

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

      children.push(optionalSection);
    }

    const logSection = document.createElement("section");
    logSection.className = "setup-log-section";
    logSection.append(dialogText("h3", "ログ"), logPre);
    syncLogElement();
    children.push(logSection);

    const footer = document.createElement("footer");
    const closeBtn = dialogButton("閉じる", () => dialog.close());
    closeBtn.setAttribute("data-action", "close");
    closeBtn.disabled = busy;
    footer.append(closeBtn);
    children.push(footer);

    dialog.replaceChildren(...children);
  }

  render();

  void Promise.all([
    onSetupState((event) => {
      if (!closed) {
        applyStateEvent(event);
      }
    }),
    onSetupLog((event) => {
      if (!closed) {
        logLines = appendSetupLogLine(logLines, event.line);
        syncLogElement();
      }
    }),
  ])
    .then(([unlistenState, unlistenLog]) => {
      if (closed) {
        unlistenState();
        unlistenLog();
        return;
      }
      unlisteners.push(unlistenState, unlistenLog);
      if (report === null) {
        void setupGetStatus()
          .then((cached) => {
            if (closed) return;
            checking = false;
            if (cached !== null) {
              applyStateEvent(cached);
            }
            void runRecheck();
          })
          .catch((error: unknown) => {
            if (closed) return;
            checking = false;
            errorMessage = formatError(error).text;
            render();
          });
      } else {
        checking = false;
        void runRecheck();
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
