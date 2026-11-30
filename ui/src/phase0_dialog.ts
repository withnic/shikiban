import { addPhase0References, pickReferenceFiles } from "./api";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { normalizePathKey } from "./projects";
import { formatError } from "./toast";

export const PHASE0_REFERENCES_NOTE =
  "エージェントは docs/references/ にコピーした資料を読んでから質問します。資料はコミットの一覧に出るので、残したくないものは外してください。";

/** 選んだファイルを足す。同じファイル（パスの大文字小文字・区切りの違いは同じとみなす）は 1 つにする（015 §3.1）。 */
export function mergeReferencePaths(current: readonly string[], picked: readonly string[]): string[] {
  const seen = new Set(current.map(normalizePathKey));
  const merged = [...current];
  for (const path of picked) {
    const key = normalizePathKey(path);
    if (!seen.has(key)) {
      seen.add(key);
      merged.push(path);
    }
  }
  return merged;
}

export function referenceFileName(path: string): string {
  return path.split(/[\\/]/).filter((part) => part.length > 0).at(-1) ?? path;
}

/**
 * 「Phase 0 を始める」ダイアログ。資料は任意で、「始める」で資料をコピーしてから `start` を呼ぶ。
 * コピーに失敗したら理由を出し、`start` は呼ばない。
 */
export function showPhase0Dialog(project: string, start: () => Promise<void>): void {
  const dialog = openDialog("Phase 0 を始める");
  let paths: string[] = [];
  let pending = false;
  const list = document.createElement("ul");
  const error = dialogText("p", "");
  error.setAttribute("role", "alert");
  const pick = dialogButton("ファイルを選ぶ…", () => void choose());
  const cancel = dialogButton("キャンセル", () => dialog.close());
  const begin = dialogButton("始める", () => void submit(), true);
  const footer = document.createElement("footer");
  footer.append(cancel, begin);
  dialog.addEventListener("cancel", (event) => { if (pending) event.preventDefault(); });
  dialog.append(
    dialogText("h2", "Phase 0 を始める"),
    dialogText("p", "資料（要件のメモ・画面の画像・仕様書の PDF など）があれば添えられます。なくても始められます。"),
    pick,
    list,
    dialogText("p", PHASE0_REFERENCES_NOTE),
    error,
    footer,
  );
  render();

  function render(): void {
    list.replaceChildren(...paths.map((path) => {
      const row = document.createElement("li");
      const remove = dialogButton("外す", () => {
        paths = paths.filter((item) => item !== path);
        render();
      });
      remove.disabled = pending;
      row.append(document.createTextNode(`${referenceFileName(path)} `), remove);
      row.setAttribute("title", path);
      return row;
    }));
    pick.disabled = cancel.disabled = begin.disabled = pending;
  }

  async function choose(): Promise<void> {
    try {
      const picked = await pickReferenceFiles();
      paths = mergeReferencePaths(paths, picked);
      error.textContent = "";
    } catch (err) {
      error.textContent = formatError(err).text;
    }
    render();
  }

  async function submit(): Promise<void> {
    pending = true;
    error.textContent = "";
    render();
    try {
      if (paths.length > 0) await addPhase0References(project, paths);
    } catch (err) {
      pending = false;
      error.textContent = formatError(err).text;
      render();
      return;
    }
    pending = false;
    dialog.close();
    await start();
  }
}
