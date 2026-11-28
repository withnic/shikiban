import {
  applySetup, checkSetupTarget, gitInit, listPresets, pickProjectFolder, previewSetup,
  type NewDefaults, type Preset, type SetupRequest, type SetupReport, type SetupResult,
} from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";

export function validProjectName(name: string): boolean {
  return /^[a-z0-9][a-z0-9._-]{0,63}$/i.test(name)
    && !name.endsWith(".")
    && !/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(name);
}

function localFolder(path: string): boolean {
  return /^[a-z]:[\\/]/i.test(path)
    && !/[\u0000-\u001f\u007f]/u.test(path)
    && !path.split(/[\\/]/u).some((part) => part === "." || part === "..");
}

export function canPreviewSetup(request: SetupRequest, presets: readonly Preset[]): boolean {
  return presets.some(({ name }) => name === request.preset)
    && (request.kind === "new"
      ? localFolder(request.parent) && validProjectName(request.name)
      : localFolder(request.dir));
}

export type SetupStep =
  | { kind: "input" }
  | { kind: "preview"; report: SetupReport }
  | { kind: "applying" }
  | { kind: "done" }
  | { kind: "error"; message: string; retryProject?: string };

type SetupEvent =
  | { kind: "previewed"; report: SetupReport }
  | { kind: "apply" }
  | { kind: "applied"; result: SetupResult };

export function nextSetupStep(step: SetupStep, event: SetupEvent): SetupStep {
  if (step.kind === "input" && event.kind === "previewed") {
    return { kind: "preview", report: event.report };
  }
  if (step.kind === "preview" && event.kind === "apply") {
    return { kind: "applying" };
  }
  if (step.kind === "applying" && event.kind === "applied") {
    const { git_error, projects } = event.result;
    return git_error === null
      ? { kind: "done" }
      : { kind: "error", message: git_error.message, retryProject: projects.selected ?? undefined };
  }
  return step;
}

export function showSetupDialog(
  defaults: NewDefaults,
  dir: string | null,
  onApplied: (result: SetupResult) => void,
  onGitInitialized: (project: string) => void,
): void {
  const title = dir === null ? "New" : "reifu を導入";
  const dialog = openDialog(title);
  const request: SetupRequest = dir === null
    ? { kind: "new", name: "", parent: defaults.parent, preset: defaults.preset }
    : { kind: "init", dir, preset: defaults.preset };
  let presets: Preset[] = [];
  let step: SetupStep = { kind: "input" };
  let pending = true;

  dialog.addEventListener("cancel", (event) => {
    if (pending) event.preventDefault();
  });

  function render(): void {
    dialog.replaceChildren(dialogText("h2", title));
    const footer = document.createElement("footer");
    const close = dialogButton(step.kind === "done" ? "閉じる" : "キャンセル", () => dialog.close());
    close.disabled = pending;
    footer.append(close);

    switch (step.kind) {
      case "input": {
        const confirm = dialogButton("確認", () => void confirmSetup(), true);
        const targetError = dialogText("p", "");
        targetError.setAttribute("aria-live", "polite");
        let timer: number | undefined;
        let validation = 0;
        const update = () => {
          const version = ++validation;
          window.clearTimeout(timer);
          confirm.disabled = true;
          targetError.textContent = "";
          if (pending || !canPreviewSetup(request, presets)) return;
          timer = window.setTimeout(async () => {
            if (!confirm.isConnected) return;
            try {
              await checkSetupTarget(request);
              if (confirm.isConnected && validation === version) confirm.disabled = false;
            } catch (err) {
              if (confirm.isConnected && validation === version) {
                targetError.textContent = formatError(err).text;
              }
            }
          }, 200);
        };
        if (request.kind === "new") {
          const input = request;
          const parent = document.createElement("input");
          parent.readOnly = true;
          parent.value = input.parent;
          const picker = dialogButton("フォルダーを選択", () => {
            pending = true;
            render();
            void pickProjectFolder().then((folder) => {
              if (folder !== null) input.parent = folder;
            }).catch(fail).finally(() => { pending = false; render(); });
          });
          picker.disabled = pending;
          dialog.append(dialogField("親フォルダー", parent), picker);
          const name = document.createElement("input");
          name.value = input.name;
          name.maxLength = 64;
          name.disabled = pending;
          const hint = dialogText("p", "");
          const validateName = () => {
            hint.textContent = input.name && !validProjectName(input.name)
              ? "名前は英数字で始め、英数字・.・_・- を使用してください。予約名と末尾のピリオドは使用できません。"
              : "";
            update();
          };
          name.addEventListener("input", () => { input.name = name.value; validateName(); });
          dialog.append(dialogField("名前", name), hint);
        } else {
          dialog.append(dialogText("p", request.dir));
        }
        const select = document.createElement("select");
        select.className = "select";
        select.disabled = pending;
        for (const preset of presets) {
          const option = dialogText("option", preset.name);
          option.value = preset.name;
          select.append(option);
        }
        select.value = request.preset;
        select.addEventListener("change", () => { request.preset = select.value; update(); });
        dialog.append(dialogField("プリセット", select), targetError);
        update();
        footer.append(confirm);
        if (pending) dialog.append(dialogText("p", "読み込み中…"));
        if (!pending && presets.length === 0) dialog.append(dialogText("p", "利用できるプリセットがありません"));
        break;
      }
      case "preview": {
        dialog.append(dialogText("p", step.report.root));
        const sections = [
          ["作られるファイル", step.report.files],
          ["変更", step.report.changed_paths],
          ["警告", step.report.warnings],
        ] as const;
        for (const [label, entries] of sections) {
          if (entries.length === 0) continue;
          const list = document.createElement("ul");
          list.append(...entries.map((entry) => dialogText("li", entry)));
          dialog.append(dialogText("h3", label), list);
        }
        footer.append(
          dialogButton("戻る", back),
          dialogButton(dir === null ? "作成" : "導入", () => void apply(), true),
        );
        break;
      }
      case "applying":
        dialog.append(dialogText("p", "適用しています…"));
        break;
      case "done":
        dialog.append(dialogText("p", "プロジェクトを登録しました。"));
        break;
      case "error": {
        const error = dialogText("pre", step.message);
        error.setAttribute("role", "alert");
        const project = step.retryProject;
        dialog.append(error);
        if (project !== undefined) {
          dialog.append(dialogText("p", "プロジェクトを登録しました。Git の初期化を再試行できます。"));
          const retry = dialogButton("Git を初期化", () => void retryGit(project), true);
          retry.disabled = pending;
          footer.append(retry);
        } else {
          footer.append(dialogButton("戻る", back));
        }
        break;
      }
    }
    dialog.append(footer);
  }

  function back(): void {
    step = { kind: "input" };
    if (presets.length === 0) void loadPresets();
    else render();
  }

  function fail(error: unknown): void {
    step = { kind: "error", message: formatError(error).text };
  }

  async function loadPresets(): Promise<void> {
    pending = true;
    render();
    try {
      presets = await listPresets();
      if (!presets.some((preset) => preset.name === request.preset)) {
        request.preset = presets[0]?.name ?? "";
      }
    } catch (error) {
      step = { kind: "error", message: `プリセットの取得\n${formatError(error).text}` };
    } finally {
      pending = false;
      render();
    }
  }

  async function confirmSetup(): Promise<void> {
    pending = true;
    render();
    try {
      const report = await previewSetup(request);
      step = nextSetupStep(step, { kind: "previewed", report });
    } catch (error) {
      step = { kind: "error", message: `作成・導入内容の確認\n${formatError(error).text}` };
    } finally {
      pending = false;
      render();
    }
  }

  async function apply(): Promise<void> {
    step = nextSetupStep(step, { kind: "apply" });
    if (step.kind !== "applying" || pending) return;
    pending = true;
    render();
    try {
      const result = await applySetup(request);
      step = nextSetupStep(step, { kind: "applied", result });
      onApplied(result);
    } catch (error) {
      step = { kind: "error", message: `作成・導入の適用\n${formatError(error).text}` };
    } finally {
      pending = false;
      render();
    }
  }

  async function retryGit(project: string): Promise<void> {
    pending = true;
    render();
    try {
      await gitInit(project);
      step = { kind: "done" };
      onGitInitialized(project);
    } catch (error) {
      step = { kind: "error", message: formatError(error).text, retryProject: project };
    } finally {
      pending = false;
      render();
    }
  }

  void loadPresets();
}
