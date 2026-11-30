import { detectExecutables, onExecutablesDetected, type ExecutableDetection, openConfigFile, pickProjectFolder, reloadConfig, saveConfig, type ConfigResponse, type SettingsInput } from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { normalizePathKey } from "./projects";
import { formatError } from "./toast";
import { renderVersionDetails, type Versions } from "./versions";
import { activeLimit, agentLimits, describeLimit, onAgentLimitsChanged } from "./limits";
import { clearLimitButton } from "./limit_actions";

/** 上限中のエージェントの一覧と「上限を解除」。上限が変わったときと 1 分ごとに描き直す。 */
export function limitsSection(dialog: HTMLDialogElement): HTMLFieldSetElement {
  const section = document.createElement("fieldset");
  const rows = document.createElement("ul");
  const render = () => {
    const now = new Date();
    const limits = agentLimits();
    const active = Object.keys(limits).sort().filter((agent) => activeLimit(limits, agent, now) !== null);
    rows.replaceChildren(...active.map((agent) => {
      const row = document.createElement("li");
      row.append(dialogText("span", `${agent}（${describeLimit(limits[agent]!, now)}）`), clearLimitButton(agent, agent));
      return row;
    }));
    section.hidden = active.length === 0;
  };
  section.append(dialogText("legend", "利用の上限"), rows);
  render();
  const stop = onAgentLimitsChanged(render);
  dialog.addEventListener("close", stop, { once: true });
  return section;
}

export function validateSettings(settings: SettingsInput): string {
  const { general, tree } = settings;
  for (const [label, path] of [["reifu", general.reifu_path], ["Git", general.git_path]]) {
    if (path && (!/^[A-Za-z]:[\\/].+\.exe$/i.test(path) || hasControl(path) || path.split(/[\\/]/).includes(".."))) {
      return `${label} の実行ファイルはローカルの絶対パス（.exe）で指定してください。`;
    }
  }
  if (general.workspace_dirs.length > 20) return "ワークスペースフォルダーは最大 20 件です。";
  if (tree.hidden.some((name) => !name || hasControl(name))) return "隠す名前には空の項目や制御文字を指定できません。";
  return "";
}

function hasControl(text: string): boolean {
  return Array.from(text).some((char) => {
    const code = char.charCodeAt(0);
    return code < 32 || (code >= 127 && code <= 159);
  });
}

function input(value: string): HTMLInputElement {
  const field = document.createElement("input");
  field.value = value;
  return field;
}

function toggles(title: string, items: readonly { id: string; name: string; enabled: boolean }[]) {
  const group = document.createElement("fieldset");
  group.append(dialogText("legend", title));
  const controls = items.map((item) => {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = item.enabled;
    group.append(dialogField(item.name, box));
    return { id: item.id, box };
  });
  return {
    group,
    enabled: () => controls.filter(({ box }) => box.checked).map(({ id }) => id),
  };
}

const executableSources = {
  config: "設定の絶対パス",
  path: "PATH",
  known: "既知の場所",
};

export function executableSection(dialog: HTMLDialogElement): HTMLFieldSetElement {
  const section = document.createElement("fieldset");
  const rows = document.createElement("ul");
  const status = dialogText("p", "");
  status.setAttribute("role", "status");

  async function scan(): Promise<void> {
    if (scanButton.disabled) return;
    scanButton.disabled = true;
    status.textContent = "検索中…";
    try {
      await detectExecutables();
      status.textContent = "";
    } catch (error) {
      status.textContent = formatError(error).text;
    } finally {
      scanButton.disabled = false;
    }
  }

  const scanButton = dialogButton("探し直す", () => { void scan(); });
  scanButton.disabled = true;
  section.append(dialogText("legend", "実行ファイル"), rows, status, scanButton);
  let closed = false;
  let stopListening: (() => void) | undefined;
  dialog.addEventListener("close", () => {
    closed = true;
    stopListening?.();
  }, { once: true });
  void onExecutablesDetected((results: ExecutableDetection[]) => {
    rows.replaceChildren(...results.map(({ name, status, path, source }) => {
      const detail = status === "found" && source !== null
        ? `${path}（${executableSources[source]}）`
        : "見つからない";
      return dialogText("li", `${name} — ${detail}`);
    }));
  }).then((unlisten) => {
    if (closed) {
      unlisten();
      return;
    }
    stopListening = unlisten;
    scanButton.disabled = false;
    void scan();
  }).catch((error: unknown) => { status.textContent = formatError(error).text; });
  return section;
}

export function showSettings(response: ConfigResponse, onOpenSetup?: () => void, onCheckUpdate?: () => Promise<void>, versions?: () => Versions): void {
  const dialog = openDialog("設定");
  const executables = executableSection(dialog);
  let busy = false;
  dialog.addEventListener("cancel", (event) => { if (busy) event.preventDefault(); });

  function render(response: ConfigResponse): void {
    const { config, config_error } = response;
    const paths = [...config.general.workspace_dirs];
    const workspace = document.createElement("fieldset");
    const folders = document.createElement("ul");
    const add = dialogButton("追加…", () => run(async () => {
      const folder = await pickProjectFolder();
      if (folder && !paths.some((path) => normalizePathKey(path) === normalizePathKey(folder))) {
        paths.push(folder);
        renderFolders();
      }
    }));
    workspace.append(
      dialogText("legend", "ワークスペースフォルダー"),
      dialogText("p", "プロジェクトを並べて置く上のフォルダーです。直下のプロジェクトが一覧に出て、New で作る場所の候補にもなります"),
      folders,
      add,
    );

    function renderFolders(): void {
      folders.replaceChildren();
      for (const [index, path] of paths.entries()) {
        const row = dialogText("li", path);
        const remove = dialogButton("削除", () => {
          paths.splice(index, 1);
          renderFolders();
        });
        remove.setAttribute("aria-label", `${path} を削除`);
        row.append(remove);
        folders.append(row);
      }
    }
    renderFolders();

    const launcher = document.createElement("select");
    launcher.add(new Option("Windows Terminal", "windows_terminal"));
    launcher.add(new Option("コンソール", "console"));
    launcher.value = config.general.launcher;
    const reifu = input(config.general.reifu_path);
    const git = input(config.general.git_path);
    const details = document.createElement("input");
    details.type = "checkbox";
    details.checked = config.general.show_details;
    const hidden = document.createElement("textarea");
    hidden.rows = 4;
    hidden.value = config.tree.hidden.join("\n");
    const agents = toggles("エージェント", config.agents);
    const editors = toggles("エディター", config.editors);
    const error = dialogText("pre", config_error ?? "");
    error.setAttribute("role", "alert");

    const form = document.createElement("fieldset");
    form.className = "settings-fields";
    form.append(workspace, dialogField("起動先", launcher), dialogField("reifu のパス（空欄は自動検出）", reifu),
      dialogField("Git のパス（空欄は自動検出）", git),
      dialogField("詳細を表示する（ファイルツリーなど）", details),
      dialogField("ツリーで隠す名前（1 行に 1 件）", hidden), agents.group, limitsSection(dialog), editors.group);

    const save = dialogButton("保存", () => {
      const settings: SettingsInput = {
        general: {
          reifu_path: reifu.value.trim(),
          git_path: git.value.trim(),
          launcher: launcher.value === "console" ? "console" : "windows_terminal",
          workspace_dirs: paths,
          show_details: details.checked,
        },
        tree: { hidden: hidden.value.split("\n").filter((line) => line.length > 0) },
        enabled_agents: agents.enabled(),
        enabled_editors: editors.enabled(),
      };
      const validation = validateSettings(settings);
      if (validation) {
        error.textContent = validation;
        return;
      }
      run(async () => {
        await saveConfig(settings);
        dialog.close();
      });
    }, true);
    const open = dialogButton("設定ファイルを開く", () => run(openConfigFile));
    const reload = dialogButton("再読み込み", () => run(async () => render(await reloadConfig())));
    const setup = dialogButton("セットアップ", () => {
      dialog.close();
      onOpenSetup?.();
    });
    const close = dialogButton("閉じる", () => dialog.close());
    const buttons = [setup, open, reload, close, save];
    function setBusy(value: boolean): void {
      busy = value;
      form.disabled = value || config_error !== null;
      for (const button of buttons) button.disabled = value;
      save.disabled ||= config_error !== null;
    }
    function run(action: () => Promise<void>): void {
      setBusy(true);
      error.textContent = config_error ?? "";
      void action().catch((err: unknown) => {
        error.textContent = formatError(err).text;
      }).finally(() => setBusy(false));
    }

    const footer = document.createElement("footer");
    if (onCheckUpdate) {
      const updateStatus = dialogText("span", "");
      updateStatus.setAttribute("role", "status");
      const check = dialogButton("更新を確かめる", () => {
        check.disabled = true;
        updateStatus.textContent = "確認中…";
        void onCheckUpdate().then(() => {
          updateStatus.textContent = "確認しました";
        }).catch(() => {
          updateStatus.textContent = "確かめられませんでした";
        }).finally(() => { check.disabled = false; });
      });
      footer.append(check, updateStatus);
    }
    footer.append(...buttons);
    dialog.replaceChildren(dialogText("h2", "設定"), dialogText("p", response.config_path),
      form, executables, ...(versions ? [renderVersionDetails(versions())] : []), error, footer);
    setBusy(false);
  }

  render(response);
}
