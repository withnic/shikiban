import {
  type CreateFeatureWorktreeResult,
  type ProjectListItem,
  createFeatureWorktree,
} from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { normalizePathKey } from "./projects";
import { formatError } from "./toast";

export type AddFeatureMode = "worktree" | "current";

export const MAX_WORKTREE_NAME_LEN = 50;

const RESERVED_WORKTREE_NAMES = new Set(["main", "master", "worktrees"]);
const RESERVED_WINDOWS_NAMES = new Set([
  "CON", "PRN", "AUX", "NUL",
  "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
  "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
]);

/**
 * 「機能追加を始める」でダイアログを開くべきか判定する（仕様 023 §3.6）。
 * 基準ワークツリー、またはグループの仲間が 1 つだけのときは開く。
 * 基準でないワークツリー（仲間が 2 つ以上）はそのままそのフォルダーで対話を始める。
 */
export function shouldOpenAddFeatureDialog(
  project: ProjectListItem,
  allProjects: readonly ProjectListItem[],
): boolean {
  const groupKey = project.group_key;
  if (typeof groupKey !== "string" || groupKey.length === 0) {
    return false;
  }
  if (project.is_base) {
    return true;
  }
  const normalized = normalizePathKey(groupKey);
  let count = 0;
  for (const item of allProjects) {
    if (
      typeof item.group_key === "string" &&
      item.group_key.length > 0 &&
      normalizePathKey(item.group_key) === normalized
    ) {
      count++;
    }
  }
  return count <= 1;
}

/**
 * bare 構成のリポジトリに属するワークツリーか判定する。
 * 通常のリポジトリは共通ディレクトリーが `.git` で終わる。
 */
export function isBareRepositoryProject(project: ProjectListItem): boolean {
  return (
    typeof project.group_key === "string" &&
    project.group_key.length > 0 &&
    !normalizePathKey(project.group_key).endsWith("\\.git")
  );
}

/** ダイアログを開いたときの作業場所の既定値（bare 構成は新規ワークツリー、ほかはこのフォルダー）。 */
export function defaultAddFeatureMode(project: ProjectListItem): AddFeatureMode {
  return isBareRepositoryProject(project) ? "worktree" : "current";
}

/**
 * ワークツリー名（フォルダー名とブランチ名）を検査する（仕様 023 §3.6）。
 * 問題がなければ null、あれば日本語の理由を返す。
 */
export function validateWorktreeName(name: string): string | null {
  if (name.length === 0 || name.length > MAX_WORKTREE_NAME_LEN) {
    return `名前は 1〜${MAX_WORKTREE_NAME_LEN} 文字で指定してください`;
  }
  if (!/^[a-z0-9]/.test(name)) {
    return "名前の先頭は英小文字または数字にしてください";
  }
  if (!/^[a-z0-9][a-z0-9_-]*$/.test(name)) {
    return "名前に使用できる文字は英小文字・数字と _ - のみです";
  }
  if (RESERVED_WORKTREE_NAMES.has(name)) {
    return `'${name}' は予約されているため使用できません`;
  }
  if (RESERVED_WINDOWS_NAMES.has(name.toUpperCase())) {
    return `Windows の予約名（${name}）は使用できません`;
  }
  return null;
}

export interface AddFeatureDialogOptions {
  project: ProjectListItem;
  onStartInCurrent: () => Promise<void>;
  onWorktreeCreated: (result: CreateFeatureWorktreeResult) => Promise<void>;
}

/**
 * 「機能追加を始める」ダイアログ（仕様 023 §3.6）。
 * 作業場所（「新しいワークツリーで始める」「このフォルダーで始める」）を選び、
 * 前者では名前を検査して `create_feature_worktree` を呼ぶ。
 */
export function showAddFeatureDialog(options: AddFeatureDialogOptions): void {
  const { project } = options;
  const dialog = openDialog("機能追加を始める");
  let mode: AddFeatureMode = defaultAddFeatureMode(project);
  let pending = false;

  const radioGroup = document.createElement("fieldset");
  radioGroup.append(dialogText("legend", "作業場所"));

  const radioWorktree = document.createElement("input");
  radioWorktree.type = "radio";
  radioWorktree.name = "add-feature-mode";
  radioWorktree.value = "worktree";
  radioWorktree.checked = mode === "worktree";

  const radioCurrent = document.createElement("input");
  radioCurrent.type = "radio";
  radioCurrent.name = "add-feature-mode";
  radioCurrent.value = "current";
  radioCurrent.checked = mode === "current";

  radioGroup.append(
    dialogField("新しいワークツリーで始める", radioWorktree),
    dialogField("このフォルダーで始める", radioCurrent),
  );

  const nameSection = document.createElement("div");
  const nameInput = document.createElement("input");
  nameInput.type = "text";
  nameInput.placeholder = "例: search-filter";
  nameInput.autocomplete = "off";

  const nameError = dialogText("p", "");
  nameError.className = "field-error";
  nameError.setAttribute("role", "alert");

  const statusText = dialogText("p", "");
  statusText.setAttribute("role", "status");

  nameSection.append(dialogField("名前（フォルダー名とブランチ名）", nameInput), nameError);

  const cancelBtn = dialogButton("キャンセル", () => {
    if (!pending) {
      dialog.close();
    }
  });
  const submitBtn = dialogButton("始める", () => void submit(), true);

  const footer = document.createElement("footer");
  footer.append(cancelBtn, submitBtn);

  dialog.addEventListener("cancel", (event) => {
    if (pending) {
      event.preventDefault();
    }
  });

  radioWorktree.addEventListener("change", () => {
    if (radioWorktree.checked) {
      mode = "worktree";
      syncState();
    }
  });
  radioCurrent.addEventListener("change", () => {
    if (radioCurrent.checked) {
      mode = "current";
      nameError.textContent = "";
      syncState();
    }
  });
  nameInput.addEventListener("input", () => {
    if (mode === "worktree") {
      nameError.textContent = validateWorktreeName(nameInput.value) ?? "";
    }
    syncState();
  });

  dialog.append(dialogText("h2", "機能追加を始める"), radioGroup, nameSection, statusText, footer);
  syncState();

  function syncState(): void {
    const isWorktree = mode === "worktree";
    nameSection.hidden = !isWorktree;
    nameInput.disabled = pending || !isWorktree;
    radioWorktree.disabled = pending;
    radioCurrent.disabled = pending;
    cancelBtn.disabled = pending;
    if (pending) {
      submitBtn.disabled = true;
      statusText.textContent = "ワークツリーを作っています…";
    } else {
      statusText.textContent = "";
      submitBtn.disabled = isWorktree && validateWorktreeName(nameInput.value) !== null;
    }
  }

  async function submit(): Promise<void> {
    if (pending) {
      return;
    }
    if (mode === "current") {
      dialog.close();
      await options.onStartInCurrent();
      return;
    }
    const name = nameInput.value;
    const reason = validateWorktreeName(name);
    if (reason !== null) {
      nameError.textContent = reason;
      syncState();
      return;
    }
    pending = true;
    nameError.textContent = "";
    syncState();
    let result: CreateFeatureWorktreeResult;
    try {
      result = await createFeatureWorktree(project.path, name);
    } catch (err) {
      pending = false;
      nameError.textContent = formatError(err).text;
      syncState();
      return;
    }
    pending = false;
    dialog.close();
    await options.onWorktreeCreated(result);
  }
}
