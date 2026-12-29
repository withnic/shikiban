import { type ErrorCode, isUiError } from "./api";

export const ERROR_LABELS: Record<ErrorCode, string> = {
  config_invalid: "設定ファイルにエラーがあります",
  path_invalid: "無効なパスです",
  path_outside_root: "プロジェクト外のパスは操作できません",
  name_invalid: "プロジェクト名が規則に合いません",
  project_exists: "作成先のフォルダーはすでに存在します",
  project_limit_reached: "プロジェクトの登録上限に達しました",
  prompt_unsupported: "このエージェントは最初の指示に対応していません",
  command_not_found: "実行ファイルが見つかりません",
  unsafe_argument: "安全でない文字を含む引数は実行できません",
  launch_failed: "プロセスの起動に失敗しました",
  reifu_not_found: "reifu が見つかりません",
  git_not_found: "Git が見つかりません",
  reifu_failed: "reifu の実行に失敗しました",
  nested_repo_unconfirmed: "入れ子のリポジトリの作成には確認が必要です",
  git_failed: "Git の実行に失敗しました",
  reifu_bad_output: "reifu の出力を読み取れませんでした",
  busy: "別の操作を実行中です",
  timeout: "操作がタイムアウトしました",
  storage_failed: "ファイルの保存に失敗しました",
  setup_failed: "セットアップの処理に失敗しました",
  cancelled: "操作を中止しました",
  chat_unavailable: "この AI のチャットは利用できません",
};

export interface FormattedError {
  code: ErrorCode | "unknown";
  title: string;
  detail: string;
  text: string;
}

function isKnownErrorCode(code: string): code is ErrorCode {
  return Object.prototype.hasOwnProperty.call(ERROR_LABELS, code);
}

export function formatError(err: unknown): FormattedError {
  if (isUiError(err)) {
    const known = isKnownErrorCode(err.code);
    const code: ErrorCode | "unknown" = known ? err.code : "unknown";
    const title = known ? ERROR_LABELS[err.code] : "エラーが発生しました";
    const detail = err.message.trim();
    const text = detail.length > 0 && detail !== title ? `${title}: ${detail}` : title;
    return { code, title, detail, text };
  }
  if (err instanceof Error) {
    const detail = err.message.trim();
    const title = "予期しないエラーが発生しました";
    return {
      code: "unknown",
      title,
      detail,
      text: detail.length > 0 ? `${title}: ${detail}` : title,
    };
  }
  if (typeof err === "string" && err.trim().length > 0) {
    const detail = err.trim();
    const title = "予期しないエラーが発生しました";
    return { code: "unknown", title, detail, text: `${title}: ${detail}` };
  }
  const title = "予期しないエラーが発生しました";
  return { code: "unknown", title, detail: "", text: title };
}

export type ToastVariant = "error" | "warning" | "info";

export function showToast(
  container: HTMLElement,
  message: string,
  variant: ToastVariant = "info",
  durationMs = 6000,
): void {
  const toast = document.createElement("div");
  toast.className = `toast toast-${variant}`;

  const body = document.createElement("span");
  body.textContent = message;

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "toast-close";
  closeBtn.setAttribute("aria-label", "閉じる");
  closeBtn.textContent = "×";
  closeBtn.addEventListener("click", () => {
    toast.remove();
  });

  toast.append(body, closeBtn);
  container.appendChild(toast);

  if (durationMs > 0) {
    window.setTimeout(() => {
      toast.remove();
    }, durationMs);
  }
}
