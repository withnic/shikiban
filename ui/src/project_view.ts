import { presetLabel } from "./projects";
import type { AgentDef, Config, EditorDef, ProjectListItem } from "./api";
import { type ProjectTreeState, renderFileTree } from "./tree";
import { activeLimit, agentLabel, agentLimits, limitBlocker, reifuAgentName } from "./limits";
import { clearLimitButton } from "./limit_actions";

/**
 * エージェントの選択肢に利用の上限を反映する（残り時間・起動ボタン・「上限を解除」）。
 * 上限が変わったときと 1 分ごとに、作り直さずに呼び直す。
 */
export function applyAgentLimits(root: ParentNode, agents: readonly AgentDef[], now: Date = new Date()): void {
  const select = root.querySelector<HTMLSelectElement>("#agent-select");
  const launch = root.querySelector<HTMLButtonElement>("#launch-agent-btn");
  const hint = root.querySelector<HTMLElement>("#agent-limit");
  if (select === null || launch === null || hint === null) return;
  const limits = agentLimits();
  for (const option of Array.from(select.options)) {
    const agent = agents.find((a) => a.id === option.value);
    if (agent === undefined) continue;
    option.textContent = agentLabel(agent.name, activeLimit(limits, reifuAgentName(agent), now), now);
  }
  const selected = agents.find((a) => a.id === select.value);
  const reifuName = selected === undefined ? "" : reifuAgentName(selected);
  const limit = selected === undefined ? null : activeLimit(limits, reifuName, now);
  launch.disabled = limit !== null;
  hint.hidden = limit === null;
  if (selected === undefined || limit === null) {
    hint.replaceChildren();
    return;
  }
  const text = document.createElement("span");
  text.textContent = limitBlocker(selected.name, limit, now);
  hint.replaceChildren(text, clearLimitButton(reifuName, selected.name));
}

/**
 * 有効なエージェントの中から既定選択 ID を決定する。
 * `savedDefaultAgent` が有効なエージェントに一致すればそれを返し、なければ先頭、0 件なら null。
 */
export function resolveDefaultAgentId(
  agents: readonly AgentDef[],
  savedDefaultAgent: string,
): string | null {
  const enabled = agents.filter((a) => a.enabled);
  if (enabled.length === 0) {
    return null;
  }
  if (savedDefaultAgent.length > 0 && enabled.some((a) => a.id === savedDefaultAgent)) {
    return savedDefaultAgent;
  }
  return enabled[0]?.id ?? null;
}

export function getEnabledEditors(editors: readonly EditorDef[]): EditorDef[] {
  return editors.filter((e) => e.enabled);
}

export type ProjectDetailTab = "progress" | "specs";

export interface ProjectViewProps {
  project: ProjectListItem | null;
  config: Config | null;
  selectedAgentId: string | null;
  treeState: ProjectTreeState | null;
  activeTab?: ProjectDetailTab;
}

export interface ProjectViewCallbacks {
  onSelectAgent: (agentId: string) => void;
  onLaunchAgent: (agentId: string, dir?: string) => void;
  onOpenEditor: (editorId: string) => void;
  onAddFeature: () => void;
  onToggleDir: (dirPath: string) => void;
  onRefreshTree: () => void;
  onFolderContextMenu: (dirPath: string, clientX: number, clientY: number) => void;
  onSelectTab?: (tab: ProjectDetailTab) => void;
}

function setTabElementState(
  btn: HTMLButtonElement | null,
  panel: HTMLElement | null,
  active: boolean,
): void {
  if (btn !== null) {
    btn.setAttribute("aria-selected", active ? "true" : "false");
    btn.className = active ? "detail-tab active" : "detail-tab";
  }
  if (panel !== null) {
    panel.hidden = !active;
  }
}

/**
 * 中央の列の「進捗」「仕様」タブの表示だけを切り替える。
 * DOM を作り直さないため、「仕様」のスクロール位置が失われない。
 */
export function applyProjectTabVisibility(root: ParentNode, tab: ProjectDetailTab): void {
  const progressBtn = root.querySelector<HTMLButtonElement>("#tab-btn-progress");
  const specsBtn = root.querySelector<HTMLButtonElement>("#tab-btn-specs");
  const progressPanel = root.querySelector<HTMLElement>("#project-tab-progress");
  const specsPanel = root.querySelector<HTMLElement>("#project-tab-specs");
  setTabElementState(progressBtn, progressPanel, tab === "progress");
  setTabElementState(specsBtn, specsPanel, tab === "specs");
}

export function renderProjectView(
  container: HTMLElement,
  props: ProjectViewProps,
  callbacks: ProjectViewCallbacks,
): void {
  container.replaceChildren();

  const { project, config, selectedAgentId, treeState } = props;
  if (project === null) {
    const empty = document.createElement("p");
    empty.className = "project-detail-empty";
    empty.textContent = "左の一覧からプロジェクトを選択してください。";
    container.appendChild(empty);
    return;
  }

  // プロジェクトヘッダー
  const header = document.createElement("header");
  header.className = "project-header";

  const title = document.createElement("h2");
  title.className = "project-detail-title";
  title.textContent = project.name;

  const path = document.createElement("p");
  path.className = "project-detail-path";
  path.textContent = project.path;

  header.append(title);
  const preset = presetLabel(project.preset);
  if (preset) {
    const kind = document.createElement("span");
    kind.className = "badge";
    kind.textContent = preset;
    header.append(kind);
  }
  header.append(path);
  container.appendChild(header);

  if (project.missing) {
    const notice = document.createElement("div");
    notice.className = "project-detail-missing";
    notice.textContent =
      "このフォルダーが見つかりません。移動・削除された場合は「一覧から外す」で登録を解除できます。";
    container.appendChild(notice);
    return;
  }

  // Phase 3 / 4 の段階表示・reifu パネル差し込み口
  const stageSlot = document.createElement("div");
  stageSlot.id = "project-stage-slot";
  stageSlot.className = "project-stage-slot";

  // 仕様 023 §3.7・§3.8 のマージ / 片付けボタン差し込み口
  const worktreeActionsSlot = document.createElement("div");
  worktreeActionsSlot.id = "project-worktree-actions-slot";
  worktreeActionsSlot.className = "worktree-actions-slot";
  worktreeActionsSlot.hidden = true;

  // エージェント起動・エディターで開くツールバー
  if (config !== null) {
    const toolbar = document.createElement("section");
    toolbar.className = "project-actions";
    toolbar.setAttribute("aria-label", "プロジェクト操作");

    // エージェント起動グループ
    const agentGroup = document.createElement("div");
    agentGroup.className = "action-group";

    const enabledAgents = config.agents.filter((a) => a.enabled);
    if (enabledAgents.length === 0) {
      const hint = document.createElement("span");
      hint.className = "action-hint";
      hint.textContent = "設定でエージェントを有効にしてください";
      agentGroup.appendChild(hint);
    } else {
      const label = document.createElement("label");
      label.className = "action-label";
      label.htmlFor = "agent-select";
      label.textContent = "エージェント:";

      const select = document.createElement("select");
      select.id = "agent-select";
      select.className = "select";

      const effectiveId =
        selectedAgentId !== null && enabledAgents.some((a) => a.id === selectedAgentId)
          ? selectedAgentId
          : enabledAgents[0]!.id;

      for (const agent of enabledAgents) {
        const opt = document.createElement("option");
        opt.value = agent.id;
        opt.textContent = agent.name;
        opt.selected = agent.id === effectiveId;
        select.appendChild(opt);
      }

      select.addEventListener("change", () => {
        applyAgentLimits(agentGroup, enabledAgents);
        callbacks.onSelectAgent(select.value);
      });

      const launchBtn = document.createElement("button");
      launchBtn.id = "launch-agent-btn";
      launchBtn.type = "button";
      launchBtn.className = "btn btn-primary";
      launchBtn.textContent = "エージェントを起動";
      launchBtn.addEventListener("click", () => {
        callbacks.onLaunchAgent(select.value);
      });

      const limitHint = document.createElement("div");
      limitHint.id = "agent-limit";
      limitHint.className = "action-hint agent-limit";
      limitHint.setAttribute("role", "status");
      limitHint.hidden = true;

      agentGroup.append(label, select, launchBtn, limitHint);
    }

    toolbar.appendChild(agentGroup);
    applyAgentLimits(agentGroup, enabledAgents);

    const menu = document.createElement("details");
    menu.id = "project-menu";
    menu.className = "action-group";
    menu.hidden = true;
    const summary = document.createElement("summary");
    summary.textContent = "プロジェクト操作";
    const feature = document.createElement("button");
    feature.id = "project-add-feature";
    feature.className = "btn";
    feature.type = "button";
    feature.textContent = "機能追加を始める";
    feature.addEventListener("click", callbacks.onAddFeature);
    const reason = document.createElement("span");
    reason.id = "project-add-feature-reason";
    reason.className = "action-hint";
    menu.append(summary, feature, reason);
    toolbar.appendChild(menu);

    // 作ったプログラムの起動・インストーラー（016）。中身は main.ts が読み込んでから入れる。
    const commandsSlot = document.createElement("div");
    commandsSlot.id = "project-commands-slot";
    commandsSlot.className = "action-group";
    toolbar.appendChild(commandsSlot);
    // 作ったアプリのアイコン（017）。ts-electron のときだけ main.ts が中身を入れる。
    const iconSlot = document.createElement("div");
    iconSlot.id = "project-icon-slot";
    iconSlot.className = "action-group";
    toolbar.appendChild(iconSlot);

    // エディター起動グループ
    const enabledEditors = getEnabledEditors(config.editors);
    if (enabledEditors.length > 0) {
      const editorGroup = document.createElement("div");
      editorGroup.className = "action-group";

      const editorLabel = document.createElement("span");
      editorLabel.className = "action-label";
      editorLabel.textContent = "エディターで開く:";
      editorGroup.appendChild(editorLabel);

      for (const editor of enabledEditors) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "btn";
        btn.textContent = editor.name;
        btn.addEventListener("click", () => {
          callbacks.onOpenEditor(editor.id);
        });
        editorGroup.appendChild(btn);
      }

      toolbar.appendChild(editorGroup);
    }

    container.appendChild(toolbar);
  }
  container.appendChild(stageSlot);
  container.appendChild(worktreeActionsSlot);

  const activeTab: ProjectDetailTab = props.activeTab ?? "progress";
  const tabBar = document.createElement("div");
  tabBar.className = "detail-tabs";
  tabBar.setAttribute("role", "tablist");
  tabBar.setAttribute("aria-label", "プロジェクトの表示切り替え");

  const progressTabBtn = document.createElement("button");
  progressTabBtn.id = "tab-btn-progress";
  progressTabBtn.type = "button";
  progressTabBtn.setAttribute("role", "tab");
  progressTabBtn.setAttribute("aria-controls", "project-tab-progress");
  progressTabBtn.textContent = "進捗";
  progressTabBtn.addEventListener("click", () => {
    callbacks.onSelectTab?.("progress");
  });

  const specsTabBtn = document.createElement("button");
  specsTabBtn.id = "tab-btn-specs";
  specsTabBtn.type = "button";
  specsTabBtn.setAttribute("role", "tab");
  specsTabBtn.setAttribute("aria-controls", "project-tab-specs");
  specsTabBtn.textContent = "仕様";
  specsTabBtn.addEventListener("click", () => {
    callbacks.onSelectTab?.("specs");
  });

  tabBar.append(progressTabBtn, specsTabBtn);
  container.appendChild(tabBar);

  const progressPanel = document.createElement("div");
  progressPanel.id = "project-tab-progress";
  progressPanel.className = "detail-tab-panel";
  progressPanel.setAttribute("role", "tabpanel");
  progressPanel.setAttribute("aria-labelledby", "tab-btn-progress");

  const specsPanel = document.createElement("div");
  specsPanel.id = "project-tab-specs";
  specsPanel.className = "detail-tab-panel detail-tab-panel-specs";
  specsPanel.setAttribute("role", "tabpanel");
  specsPanel.setAttribute("aria-labelledby", "tab-btn-specs");

  const progressSlot = document.createElement("div");
  progressSlot.id = "project-progress-slot";
  progressSlot.className = "project-progress-slot";
  progressPanel.appendChild(progressSlot);

  const runSlot = document.createElement("div");
  runSlot.id = "project-run-slot";
  progressPanel.appendChild(runSlot);

  // Phase 3 の reifu パネル差し込み口
  const reifuSlot = document.createElement("div");
  reifuSlot.id = "project-reifu-slot";
  reifuSlot.className = "project-reifu-slot";
  progressPanel.appendChild(reifuSlot);

  container.append(progressPanel, specsPanel);
  setTabElementState(progressTabBtn, progressPanel, activeTab === "progress");
  setTabElementState(specsTabBtn, specsPanel, activeTab === "specs");

  // ファイルツリーは詳細を表示するとき（プロモード）だけ出す（仕様 019）。
  if (config === null || !config.general.show_details) return;

  // ファイルツリーセクション
  const treeSection = document.createElement("section");
  treeSection.className = "tree-section";
  treeSection.setAttribute("aria-label", "ファイルツリー");

  const treeHeader = document.createElement("div");
  treeHeader.className = "tree-header";

  const treeTitle = document.createElement("h3");
  treeTitle.className = "tree-title";
  treeTitle.textContent = "ファイル";

  const treeHint = document.createElement("span");
  treeHint.className = "tree-hint";
  treeHint.textContent = "フォルダーを右クリックしてエージェントを起動できます";

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "btn";
  refreshBtn.textContent = "再読み込み";
  refreshBtn.addEventListener("click", () => {
    callbacks.onRefreshTree();
  });

  treeHeader.append(treeTitle, treeHint, refreshBtn);

  const treeBody = document.createElement("div");
  treeBody.id = "file-tree-body";
  treeBody.className = "tree-body";

  if (treeState !== null) {
    renderFileTree(treeBody, project.path, treeState, {
      onToggleDir: callbacks.onToggleDir,
      onFolderContextMenu: callbacks.onFolderContextMenu,
    });
  }

  treeSection.append(treeHeader, treeBody);
  progressPanel.appendChild(treeSection);
}
