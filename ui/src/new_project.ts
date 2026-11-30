import {
  applySetup, checkSetupTarget, gitInit, listPresets, pickProjectFolder, previewSetup,
  type NewDefaults, type Preset, type SetupRequest, type SetupPreview, type SetupResult,
} from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";
import { normalizePathKey } from "./projects";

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

/** 「Phase 0 で決める」で作るプリセット。 */
export const PHASE0_PRESET = "minimal";

const PRESET_DESCRIPTIONS: Readonly<Record<string, string>> = {
  "go-cli": "Go のコマンドラインツール",
  "rust-cli": "Rust のコマンドラインツール",
  "ts-web": "TypeScript の Web アプリ",
  "ts-electron": "TypeScript の Windows アプリ（Electron）",
};

/** 組み込みのプリセットには説明を付ける（`ts-electron — TypeScript の Windows アプリ（Electron）`）。 */
export function presetDescriptionLabel(name: string, builtin = true): string {
  const description = builtin ? PRESET_DESCRIPTIONS[name] : undefined;
  return description === undefined ? name : `${name} — ${description}`;
}

export function presetOptionLabel(preset: Preset): string {
  if (preset.name === PHASE0_PRESET) return "Phase 0 で決める（おすすめ）";
  return presetDescriptionLabel(preset.name, preset.source === "builtin");
}

/** 「Phase 0 で決める」（minimal）を一番上にし、minimal を 2 つ並べない。 */
export function orderedPresets(presets: readonly Preset[]): Preset[] {
  return [
    ...presets.filter((preset) => preset.name === PHASE0_PRESET),
    ...presets.filter((preset) => preset.name !== PHASE0_PRESET),
  ];
}

/** 011 より前に保存されたプリセット（多くは既定の rust-cli）は使わず、「Phase 0 で決める」にする。 */
export function initialPreset(defaults: NewDefaults): string {
  return defaults.preset_chosen === true && defaults.preset !== "" ? defaults.preset : PHASE0_PRESET;
}

export const PHASE0_HINT = "何を作るかを Phase 0 で話したあと、設計のコミットのときに合うプリセットへ切り替えます";

export function canPreviewSetup(request: SetupRequest, presets: readonly Preset[]): boolean {
  return presets.some(({ name }) => name === request.preset)
    && (request.kind === "new"
      ? localFolder(request.parent) && validProjectName(request.name)
      : localFolder(request.dir));
}

export type SetupStep =
  | { kind: "input" }
  | { kind: "preview"; preview: SetupPreview }
  | { kind: "applying" }
  | { kind: "done"; workspaceError?: string }
  | { kind: "error"; message: string; retryProject?: string };

type SetupEvent =
  | { kind: "previewed"; preview: SetupPreview }
  | { kind: "apply" }
  | { kind: "applied"; result: SetupResult };

export function nextSetupStep(step: SetupStep, event: SetupEvent): SetupStep {
  if ((step.kind === "input" || step.kind === "applying") && event.kind === "previewed") {
    return { kind: "preview", preview: event.preview };
  }
  if (step.kind === "preview" && event.kind === "apply") {
    return { kind: "applying" };
  }
  if (step.kind === "applying" && event.kind === "applied") {
    const { git_error, projects } = event.result;
    return git_error === null
      ? (event.result.workspace_error ? { kind: "done", workspaceError: event.result.workspace_error.message } : { kind: "done" })
      : { kind: "error", message: git_error.message, retryProject: projects.selected ?? undefined };
  }
  return step;
}

export function showSetupDialog(
  defaults: NewDefaults,
  dir: string | null,
  onApplied: (result: SetupResult) => void,
  onGitInitialized: (project: string) => void,
  onOpenFirstRunSetup?: () => void,
  workspaceDirs: readonly string[] = [],
): void {
  const title = dir === null ? "New" : "reifu を導入";
  const dialog = openDialog(title);
  const request: SetupRequest = dir === null
    ? { kind: "new", name: "", parent: defaults.parent || workspaceDirs[0] || "", preset: initialPreset(defaults) }
    : { kind: "init", dir, preset: initialPreset(defaults) };
  const locations = [...workspaceDirs];
  const hasWorkspace = (path: string) =>
    workspaceDirs.some((dir) => normalizePathKey(dir) === normalizePathKey(path));
  if (request.kind === "new" && request.parent) {
    const existing = locations.find((path) => normalizePathKey(path) === normalizePathKey(request.parent));
    if (existing) request.parent = existing;
    else locations.push(request.parent);
  }
  let addWorkspace = workspaceDirs.length === 0;
  const canAddWorkspace = () => request.kind === "new" && request.parent !== ""
    && workspaceDirs.length < 20 && !hasWorkspace(request.parent);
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
          const parent = document.createElement("select");
          parent.disabled = pending;
          if (!input.parent) {
            const placeholder = dialogText("option", "作る場所を選んでください");
            placeholder.value = "";
            placeholder.disabled = true;
            parent.append(placeholder);
          }
          for (const path of locations) {
            const option = dialogText("option", path);
            option.value = path;
            parent.append(option);
          }
          const other = dialogText("option", "ほかのフォルダーを選ぶ…");
          other.value = "pick-folder";
          parent.append(other);
          parent.value = input.parent;
          const choose = (path: string) => {
            if (normalizePathKey(input.parent) !== normalizePathKey(path)) {
              addWorkspace = workspaceDirs.length === 0;
            }
            input.parent = path;
          };
          parent.addEventListener("change", () => {
            if (parent.value !== other.value) {
              choose(parent.value);
              render();
              return;
            }
            pending = true;
            render();
            void pickProjectFolder().then((folder) => {
              if (folder === null) return;
              const existing = locations.find((path) => normalizePathKey(path) === normalizePathKey(folder));
              if (!existing) locations.push(folder);
              choose(existing ?? folder);
            }).catch(fail).finally(() => { pending = false; render(); });
          });
          dialog.append(dialogField("作る場所（ワークスペース）", parent));
          if (canAddWorkspace()) {
            const checkbox = document.createElement("input");
            checkbox.type = "checkbox";
            checkbox.checked = addWorkspace;
            checkbox.disabled = pending;
            checkbox.addEventListener("change", () => { addWorkspace = checkbox.checked; });
            dialog.append(dialogField(
              "このフォルダーをワークスペースに足す（次から、この中のプロジェクトが一覧に出ます）",
              checkbox,
            ));
          }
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
        for (const preset of orderedPresets(presets)) {
          const option = dialogText("option", presetOptionLabel(preset));
          option.value = preset.name;
          select.append(option);
        }
        select.value = request.preset;
        const phase0Hint = dialogText("p", "");
        phase0Hint.className = "setup-preset-hint";
        const showHint = () => {
          phase0Hint.textContent = request.preset === PHASE0_PRESET ? PHASE0_HINT : "";
        };
        showHint();
        select.addEventListener("change", () => { request.preset = select.value; showHint(); update(); });
        dialog.append(dialogField("プリセット", select), phase0Hint, targetError);
        update();
        footer.append(confirm);
        if (pending) dialog.append(dialogText("p", "読み込み中…"));
        if (!pending && presets.length === 0) dialog.append(dialogText("p", "利用できるプリセットがありません"));
        break;
      }
      case "preview": {
        const { report, parent_repo } = step.preview;
        const missingTools = step.preview.missing_tools ?? [];
        dialog.append(dialogText("p", report.root));
        let checkbox: HTMLInputElement | undefined;
        const submit = dialogButton(dir === null ? "作成" : "導入", () => void apply(checkbox?.checked ?? false), true);
        if (missingTools.length > 0) {
          const toolNames = missingTools.map((tool) => tool.label).join("・");
          const toolWarning = document.createElement("div");
          toolWarning.className = "reifu-warnings-alert setup-preset-warning";
          toolWarning.setAttribute("role", "status");
          const warningText = dialogText("p", `このプリセットのランには ${toolNames} が要ります`);
          const openSetupBtn = dialogButton("セットアップを開く", () => {
            onOpenFirstRunSetup?.();
          });
          toolWarning.append(warningText, openSetupBtn);
          dialog.append(toolWarning);
        }
        if (parent_repo !== null) {
          const warning = dialogText(
            "p",
            `このフォルダーは Git リポジトリ「${parent_repo}」の中にあります。Git を初期化すると入れ子のリポジトリができ、親からは未追跡のフォルダーに見えます。`,
          );
          warning.className = "reifu-warnings-alert";
          warning.setAttribute("role", "alert");
          const consent = document.createElement("input");
          consent.type = "checkbox";
          submit.disabled = true;
          consent.addEventListener("change", () => { submit.disabled = !consent.checked; });
          checkbox = consent;
          dialog.append(warning, dialogField("入れ子のリポジトリを作る", consent));
        }
        const sections = [
          ["作られるファイル", report.files],
          ["変更", report.changed_paths],
          ["警告", report.warnings],
        ] as const;
        for (const [label, entries] of sections) {
          if (entries.length === 0) continue;
          const list = document.createElement("ul");
          list.append(...entries.map((entry) => dialogText("li", entry)));
          dialog.append(dialogText("h3", label), list);
        }
        footer.append(dialogButton("戻る", back), submit);
        break;
      }
      case "applying":
        dialog.append(dialogText("p", "適用しています…"));
        break;
      case "done":
        dialog.append(dialogText("p", "プロジェクトを登録しました。"));
        if (step.workspaceError) {
          const warning = dialogText("p", `ワークスペースの保存に失敗しました。 ${step.workspaceError}`);
          warning.setAttribute("role", "alert");
          dialog.append(warning);
        }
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
        request.preset = orderedPresets(presets)[0]?.name ?? "";
      }
    } catch (error) {
      step = { kind: "error", message: `プリセットの取得\n${formatError(error).text}` };
    } finally {
      pending = false;
      render();
    }
  }

  async function refreshPreview(): Promise<void> {
    try {
      const preview = await previewSetup(request);
      step = nextSetupStep(step, { kind: "previewed", preview });
    } catch (error) {
      step = { kind: "error", message: `作成・導入内容の確認\n${formatError(error).text}` };
    }
  }

  async function confirmSetup(): Promise<void> {
    pending = true;
    render();
    await refreshPreview();
    pending = false;
    render();
  }

  async function apply(allowNestedRepo: boolean): Promise<void> {
    if (pending || step.kind !== "preview" || (step.preview.parent_repo !== null && !allowNestedRepo)) return;
    step = nextSetupStep(step, { kind: "apply" });
    pending = true;
    render();
    try {
      const result = await applySetup({
        ...request,
        allow_nested_repo: allowNestedRepo,
        ...(canAddWorkspace() && addWorkspace ? { add_workspace: true } : {}),
      });
      step = nextSetupStep(step, { kind: "applied", result });
      onApplied(result);
    } catch (error) {
      const formatted = formatError(error);
      if (formatted.code === "nested_repo_unconfirmed") {
        await refreshPreview();
        return;
      }
      step = { kind: "error", message: `作成・導入の適用\n${formatted.text}` };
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
