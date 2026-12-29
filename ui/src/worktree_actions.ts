import {
  type AgentDef,
  type MergeWorktreeResult,
  type ProjectListItem,
  type ProjectOverview,
  type RemoveWorktreeResult,
  type Stage,
  type WorktreeMergePreview,
  type WorktreeRemovalPreview,
  mergeWorktree,
  previewWorktreeMerge,
  previewWorktreeRemoval,
  removeWorktree,
} from "./api";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";

export interface WorktreeActionButton {
  label: string;
  disabled: boolean;
  reason: string | null;
}

export interface WorktreeActionsModel {
  merge: WorktreeActionButton | null;
  remove: WorktreeActionButton | null;
}

export interface WorktreeActionsInput {
  project: ProjectListItem | null;
  overview: ProjectOverview | null;
  stage: Stage | null;
  isRunning: boolean;
  isChatting: boolean;
}

export function isEnvFilePath(path: string): boolean {
  const trimmed = path.replace(/[\\/]+$/, "");
  const parts = trimmed.split(/[\\/]/);
  const name = parts[parts.length - 1] ?? trimmed;
  return name.toLowerCase().startsWith(".env");
}

/**
 * 中央の列に出す「<基準ブランチ> にマージ」「ワークツリーを片付ける」の表示状態を作る（仕様 023 §3.7・§3.8）。
 */
export function buildWorktreeActionsModel(input: WorktreeActionsInput): WorktreeActionsModel {
  const { project, overview, stage, isRunning, isChatting } = input;
  if (project === null || project.missing || project.is_base) {
    return { merge: null, remove: null };
  }
  const worktree = overview?.worktree ?? null;
  if (worktree === null) {
    return { merge: null, remove: null };
  }

  let merge: WorktreeActionButton | null = null;
  if (worktree.ahead > 0) {
    let reason: string | null = null;
    if (isRunning) {
      reason = "ランが実行中のためマージできません";
    } else if (isChatting) {
      reason = "AI チャットが応答中のためマージできません";
    } else if (worktree.dirty) {
      reason = "未コミットの変更があるためマージできません";
    } else if (stage !== "done") {
      reason = "段階が完了していないためマージできません";
    }
    merge = {
      label: `${worktree.base_branch} にマージ`,
      disabled: reason !== null,
      reason,
    };
  }

  let removeReason: string | null = null;
  if (isRunning) {
    removeReason = "ランが実行中のため片付けられません";
  } else if (isChatting) {
    removeReason = "AI チャットが応答中のため片付けられません";
  } else if (worktree.dirty) {
    removeReason = "未コミットの変更があるため片付けられません";
  } else if (worktree.ahead > 0) {
    removeReason = `${worktree.base_branch} に取り込んでいないコミットがあるため片付けられません`;
  }

  const remove: WorktreeActionButton = {
    label: "ワークツリーを片付ける",
    disabled: removeReason !== null,
    reason: removeReason,
  };

  return { merge, remove };
}

export interface RenderWorktreeActionsCallbacks {
  onMerge: () => void;
  onRemove: () => void;
}

export function renderWorktreeActions(
  slot: HTMLElement,
  model: WorktreeActionsModel,
  callbacks: RenderWorktreeActionsCallbacks,
): void {
  slot.replaceChildren();
  if (model.merge === null && model.remove === null) {
    slot.hidden = true;
    return;
  }
  slot.hidden = false;

  if (model.merge !== null) {
    const item = document.createElement("div");
    item.className = "worktree-action-item";
    const btn = document.createElement("button");
    btn.id = "worktree-merge-btn";
    btn.type = "button";
    btn.className = "btn btn-primary";
    btn.textContent = model.merge.label;
    btn.disabled = model.merge.disabled;
    btn.addEventListener("click", callbacks.onMerge);
    item.appendChild(btn);
    if (model.merge.reason !== null) {
      const reason = document.createElement("span");
      reason.className = "worktree-action-reason";
      reason.textContent = model.merge.reason;
      item.appendChild(reason);
    }
    slot.appendChild(item);
  }

  if (model.remove !== null) {
    const item = document.createElement("div");
    item.className = "worktree-action-item";
    const btn = document.createElement("button");
    btn.id = "worktree-remove-btn";
    btn.type = "button";
    btn.className = "btn btn-danger-outline";
    btn.textContent = model.remove.label;
    btn.disabled = model.remove.disabled;
    btn.addEventListener("click", callbacks.onRemove);
    item.appendChild(btn);
    if (model.remove.reason !== null) {
      const reason = document.createElement("span");
      reason.className = "worktree-action-reason";
      reason.textContent = model.remove.reason;
      item.appendChild(reason);
    }
    slot.appendChild(item);
  }
}

export interface MergeWorktreeDialogOptions {
  project: ProjectListItem;
  selectedAgent: AgentDef | null;
  onMerged: (result: MergeWorktreeResult) => void;
  onResolveMerge: () => Promise<void>;
}

export function showMergeWorktreeDialog(options: MergeWorktreeDialogOptions): void {
  const { project, selectedAgent } = options;
  const dialog = openDialog("ブランチをマージ");
  let preview: WorktreeMergePreview | null = null;
  let pending = false;

  const heading = dialogText("h2", "ブランチをマージ");
  const body = document.createElement("div");
  body.className = "worktree-dialog-body";
  const statusText = dialogText("p", "取り込み内容を確認しています…");
  statusText.setAttribute("role", "status");
  body.appendChild(statusText);

  const errorText = dialogText("p", "");
  errorText.className = "field-error";
  errorText.setAttribute("role", "alert");

  const footer = document.createElement("footer");
  const cancelBtn = dialogButton("キャンセル", () => {
    if (!pending) dialog.close();
  });
  const mergeBtn = dialogButton("マージ", () => void doMerge(), true);
  mergeBtn.disabled = true;

  const canResolve = selectedAgent !== null && selectedAgent.prompt_args.length > 0;
  const resolveBtn = dialogButton("AI に解消を頼む", () => void doResolve(), false);
  resolveBtn.hidden = true;
  resolveBtn.disabled = !canResolve;
  if (!canResolve) {
    resolveBtn.title =
      selectedAgent === null
        ? "設定でエージェントを有効にしてください"
        : `${selectedAgent.name} は最初の指示（prompt_args）に対応していません`;
  }

  footer.append(cancelBtn, resolveBtn, mergeBtn);
  dialog.append(heading, body, errorText, footer);

  dialog.addEventListener("cancel", (event) => {
    if (pending) event.preventDefault();
  });

  void previewWorktreeMerge(project.path)
    .then((res) => {
      preview = res;
      heading.textContent = `${res.branch} を ${res.base_branch} にマージ`;
      body.replaceChildren();

      const dest = dialogText("p", `取り込み先フォルダー: ${res.base_path}`);
      dest.className = "worktree-dialog-meta";
      const noPush = dialogText("p", "push はしません（ローカルのブランチだけを更新します）。");
      noPush.className = "worktree-dialog-note";
      body.append(dest, noPush);

      if (res.behind > 0) {
        const warn = dialogText(
          "p",
          `基準ブランチより ${res.behind} 件遅れています。取り込んだあとの組み合わせはまだテストされていません。`,
        );
        warn.className = "worktree-warning";
        warn.setAttribute("role", "alert");
        body.appendChild(warn);
      }

      const commitsTitle = dialogText(
        "h3",
        `取り込むコミット（${res.ahead} 件）`,
      );
      body.appendChild(commitsTitle);
      if (res.commits.length === 0) {
        body.appendChild(dialogText("p", "取り込むコミットはありません。"));
      } else {
        const list = document.createElement("ul");
        list.className = "worktree-dialog-list";
        for (const subject of res.commits) {
          list.appendChild(dialogText("li", subject));
        }
        body.appendChild(list);
        const remaining = res.ahead - res.commits.length;
        if (remaining > 0) {
          body.appendChild(dialogText("p", `ほか ${remaining} 件のコミットがあります。`));
        }
      }

      if (res.conflicts.length > 0) {
        const conflictWarn = dialogText(
          "p",
          `衝突するファイルが ${res.conflicts.length} 件あります。解消してからマージしてください。`,
        );
        conflictWarn.className = "worktree-warning";
        conflictWarn.setAttribute("role", "alert");
        const conflictList = document.createElement("ul");
        conflictList.className = "worktree-dialog-list worktree-conflict-list";
        for (const file of res.conflicts) {
          conflictList.appendChild(dialogText("li", file));
        }
        body.append(conflictWarn, conflictList);
        mergeBtn.disabled = true;
        resolveBtn.hidden = false;
        resolveBtn.disabled = !canResolve;
        if (!canResolve) {
          body.appendChild(
            dialogText(
              "p",
              selectedAgent === null
                ? "設定でエージェントを有効にしてください。"
                : `${selectedAgent.name} は最初の指示（prompt_args）に対応していません。`,
            ),
          );
        }
      } else {
        mergeBtn.disabled = res.ahead === 0;
        resolveBtn.hidden = true;
      }
    })
    .catch((err: unknown) => {
      body.replaceChildren();
      errorText.textContent = formatError(err).text;
      mergeBtn.disabled = true;
    });

  async function doMerge(): Promise<void> {
    if (pending || preview === null || preview.conflicts.length > 0) return;
    pending = true;
    mergeBtn.disabled = true;
    cancelBtn.disabled = true;
    resolveBtn.disabled = true;
    errorText.textContent = "";
    try {
      const result = await mergeWorktree(project.path, preview.head);
      pending = false;
      dialog.close();
      options.onMerged(result);
    } catch (err) {
      pending = false;
      cancelBtn.disabled = false;
      mergeBtn.disabled = false;
      resolveBtn.disabled = !canResolve;
      errorText.textContent = formatError(err).text;
    }
  }

  async function doResolve(): Promise<void> {
    if (pending || !canResolve) return;
    pending = true;
    resolveBtn.disabled = true;
    cancelBtn.disabled = true;
    try {
      await options.onResolveMerge();
      pending = false;
      dialog.close();
    } catch (err) {
      pending = false;
      cancelBtn.disabled = false;
      resolveBtn.disabled = !canResolve;
      errorText.textContent = formatError(err).text;
    }
  }
}

export interface RemoveWorktreeDialogOptions {
  project: ProjectListItem;
  intro?: string;
  onRemoved: (result: RemoveWorktreeResult) => void;
}

export function showRemoveWorktreeDialog(options: RemoveWorktreeDialogOptions): void {
  const { project, intro } = options;
  const dialog = openDialog("ワークツリーを片付ける");
  let preview: WorktreeRemovalPreview | null = null;
  let pending = false;

  const heading = dialogText("h2", "ワークツリーを片付ける");
  const body = document.createElement("div");
  body.className = "worktree-dialog-body";
  const statusText = dialogText("p", "削除される内容を確認しています…");
  statusText.setAttribute("role", "status");
  body.appendChild(statusText);

  const errorText = dialogText("p", "");
  errorText.className = "field-error";
  errorText.setAttribute("role", "alert");

  const footer = document.createElement("footer");
  const cancelBtn = dialogButton("キャンセル", () => {
    if (!pending) dialog.close();
  });
  const removeBtn = dialogButton("片付ける", () => void doRemove(), false);
  removeBtn.className = "btn btn-danger";
  removeBtn.disabled = true;

  footer.append(cancelBtn, removeBtn);
  dialog.append(heading, body, errorText, footer);

  dialog.addEventListener("cancel", (event) => {
    if (pending) event.preventDefault();
  });

  void previewWorktreeRemoval(project.path)
    .then((res) => {
      preview = res;
      body.replaceChildren();

      if (intro !== undefined && intro.length > 0) {
        const introEl = dialogText("p", intro);
        introEl.className = "worktree-dialog-intro";
        body.appendChild(introEl);
      }

      const folderEl = dialogText("p", `消えるフォルダー: ${res.path}`);
      folderEl.className = "worktree-dialog-meta";
      const branchLabel = res.branch ?? "（切り離された HEAD）";
      const branchEl = dialogText("p", `消えるローカルブランチ: ${branchLabel}`);
      branchEl.className = "worktree-dialog-meta";
      body.append(folderEl, branchEl);

      if (res.ignored.length > 0) {
        const ignoredHeading = dialogText(
          "h3",
          `無視しているファイル・フォルダー（${res.ignored_total} 件・一緒に消えます）`,
        );
        body.appendChild(ignoredHeading);
        const hasEnv = res.ignored.some((p) => isEnvFilePath(p));
        if (hasEnv) {
          const envWarn = dialogText(
            "p",
            ".env で始まるファイルがあります（中身は読んでいません）。必要な値は退避してから片付けてください。",
          );
          envWarn.className = "worktree-warning";
          envWarn.setAttribute("role", "alert");
          body.appendChild(envWarn);
        }
        const list = document.createElement("ul");
        list.className = "worktree-dialog-list";
        for (const item of res.ignored) {
          const li = dialogText("li", item);
          if (isEnvFilePath(item)) {
            li.className = "worktree-env-item";
          }
          list.appendChild(li);
        }
        body.appendChild(list);
        const remaining = res.ignored_total - res.ignored.length;
        if (remaining > 0) {
          body.appendChild(dialogText("p", `ほか ${remaining} 件あります。`));
        }
      } else {
        body.appendChild(
          dialogText("p", "git が無視しているファイル・フォルダーはありません。"),
        );
      }

      removeBtn.disabled = false;
    })
    .catch((err: unknown) => {
      body.replaceChildren();
      errorText.textContent = formatError(err).text;
      removeBtn.disabled = true;
    });

  async function doRemove(): Promise<void> {
    if (pending || preview === null) return;
    pending = true;
    removeBtn.disabled = true;
    cancelBtn.disabled = true;
    errorText.textContent = "";
    try {
      const result = await removeWorktree(project.path);
      pending = false;
      dialog.close();
      options.onRemoved(result);
    } catch (err) {
      pending = false;
      cancelBtn.disabled = false;
      removeBtn.disabled = false;
      errorText.textContent = formatError(err).text;
    }
  }
}
