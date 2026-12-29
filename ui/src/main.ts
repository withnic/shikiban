import { checkNewProjectTrust, canInvestigate, showInvestigation, showPublishCheck } from "./run_checks";
import "./styles.css";
import { getVersion } from "@tauri-apps/api/app";
import { renderSidebarVersions } from "./versions";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { renderRunView, showRunDialog } from "./run_view";
import { renderUpdateNotices, updateBlockReason } from "./updates";
import { showSettings } from "./settings";
import {
  applyFirstRunReport,
  createFirstRunLifecycleState,
  renderSetupBanner,
  showFirstRunSetupDialog,
} from "./first_run_setup";
import {
  type AgentDef,
  type ProjectCommand,
  type ProjectIcon,
  type ProjectInstaller,
  openProjectInstallerFolder,
  pickIconFile,
  projectCommands,
  projectIcon,
  projectInstaller,
  replaceAppIcon,
  runProjectCommand,
  type UpdateNotices,
  type UpdateProduct,
  applyUpdate,
  checkShikibanUpdate,
  getUpdateNotices,
  onUpdatesChanged,
  skipUpdate,
  type Config,
  type ConfigResponse,
  type RunDefaults,
  type RunUpdate,
  type SetupCheckReport,
  type SetupStateEvent,
  cancelRun,
  cancelRunsAndExit,
  type NewDefaults,
  type ProjectListItem,
  type ProjectListResponse,
  type PromptKind,
  addProject,
  chatCancel,
  chatReset,
  chatSend,
  getConfig,
  getProjectOverview,
  getProjectStatus,
  gitInit,
  launchAgent,
  listDir,
  listProjectDocs,
  listProjects,
  listRunning,
  openInEditor,
  readProjectDoc,
  onChatEvent,
  onConfigChanged,
  onCodexTrustWarning,
  onRunUpdated,
  onRunWarning,
  onRunCloseRequested,
  onSetupState,
  pickProjectFolder,
  reifuLink,
  reifuSync,
  removeProject,
  selectProject,
  setDefaultAgent,
  setupGetStatus,
} from "./api";
import {
  buildWorktreeActionsModel,
  renderWorktreeActions,
  showMergeWorktreeDialog,
  showRemoveWorktreeDialog,
} from "./worktree_actions";
import { shouldOpenAddFeatureDialog, showAddFeatureDialog } from "./add_feature_dialog";
import { showCommitDialog } from "./commit_dialog";
import { showSetupDialog } from "./new_project";
import { showPhase0Dialog } from "./phase0_dialog";
import { installerOpenedToast, projectCommandToast, renderProjectCommands } from "./project_commands";
import { ICON_REPLACED, renderAppIcon } from "./app_icon";
import { ContextMenuController, buildFolderContextMenuItems } from "./context_menu";
import {
  type ProjectDetailTab,
  applyAgentLimits,
  applyProjectTabVisibility,
  renderProjectView,
  resolveDefaultAgentId,
} from "./project_view";
import { buildPhaseProgressModel, getActivePhaseName, renderProgressSection } from "./progress_view";
import {
  type ProjectSpecsState,
  createEmptySpecsState,
  renderSpecsPanel,
  restoreSpecsScroll,
  saveSpecsScroll,
} from "./specs_view";
import { onAgentLimitsChanged, reifuAgentName, setAgentLimits } from "./limits";
import {
  ChatController,
  type ChatLayoutState,
  computeChatLayoutState,
  createInitialChatLayoutState,
  renderChatPane,
} from "./chat";
import { DashboardPoller } from "./dashboard_poller";
import {
  buildProjectRows,
  findSelectedProject,
  formatProjectCounts,
  isSameProjectListResponse,
  normalizePathKey,
  renderProjectList,
} from "./projects";
import {
  type ReifuStateStore,
  buildStageViewModel,
  getOrCreateProjectReifuState,
  hasSyncAlerts,
  renderReifuPanel,
  renderStageSlot,
} from "./reifu_panel";
import { formatError, showToast } from "./toast";
import {
  type TreeStateStore,
  applyDirListing,
  clearDirLoading,
  clearProjectTreeListings,
  getOrCreateProjectTreeState,
  markDirError,
  markDirLoading,
  renderFileTree,
  toggleDirExpanded,
} from "./tree";

function getRequiredElement<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (el === null) {
    throw new Error(`要素が見つかりません: #${id}`);
  }
  return el as T;
}

const configErrorBanner = getRequiredElement<HTMLDivElement>("config-error-banner");
const stateWarningBanner = getRequiredElement<HTMLDivElement>("state-warning-banner");
const setupIncompleteBanner = getRequiredElement<HTMLDivElement>("setup-incomplete-banner");
const addProjectBtn = getRequiredElement<HTMLButtonElement>("add-project-btn");
const settingsBtn = getRequiredElement<HTMLButtonElement>("settings-btn");
const newProjectBtn = getRequiredElement<HTMLButtonElement>("new-project-btn");
const projectListEl = getRequiredElement<HTMLUListElement>("project-list");
const projectCountsEl = getRequiredElement<HTMLDivElement>("project-counts");
const projectDetailEl = getRequiredElement<HTMLElement>("project-detail");
const appLayoutEl = getRequiredElement<HTMLDivElement>("app-layout");
const chatPaneEl = getRequiredElement<HTMLElement>("chat-pane");
const chatReopenBtn = getRequiredElement<HTMLButtonElement>("chat-reopen-btn");
const toastContainer = getRequiredElement<HTMLDivElement>("toast-container");

let currentConfig: Config | null = null;
let newDefaults: NewDefaults = { parent: "", preset: "", agent: "" };
let selectedAgentId: string | null = null;
let currentProjects: ProjectListItem[] = [];
let currentSelected: string | null = null;
let latestListRequestId = 0;
let focusListRefreshInFlight = false;
const collapsedGroups = new Set<string>();
/** 前に完了したフェーズを開いているプロジェクト。 */
const expandedPhaseLists = new Set<string>();

let runDefaults: RunDefaults = { implementer: "claude", reviewer: "codex", no_review: true, notify: true };
const runUpdates = new Map<string, RunUpdate>();
const runningProjects = new Set<string>();
const dashboardPoller = new DashboardPoller({
  fetchOverview: getProjectOverview,
  fetchRunning: listRunning,
  normalizeKey: normalizePathKey,
  formatError: (err) => formatError(err).text,
  onChange: () => {
    renderProjectRows();
    rerenderProgressOnly();
    rerenderWorktreeActionsOnly();
    rerenderRunOnly();
    rerenderChat();
  },
});
let chatLayout: ChatLayoutState = createInitialChatLayoutState(window.innerWidth);
const chatController = new ChatController({
  send: chatSend,
  cancel: chatCancel,
  reset: chatReset,
  formatError: (err) => formatError(err).text,
  isProjectRunning: (project) => {
    const key = normalizePathKey(project);
    return runningProjects.has(key) || dashboardPoller.getRunning().has(key);
  },
  onChange: () => {
    rerenderChat();
    rerenderWorktreeActionsOnly();
  },
});

function applyChatLayout(): void {
  appLayoutEl.classList.toggle("chat-narrow", chatLayout.narrow);
  chatPaneEl.hidden = chatLayout.collapsed;
  chatReopenBtn.hidden = !chatLayout.collapsed;
}

function rerenderChat(): void {
  renderChatPane(chatPaneEl, chatController, {
    onCollapse: () => {
      chatLayout = { ...chatLayout, collapsed: true };
      applyChatLayout();
    },
  });
}
const updateNoticesElement = getRequiredElement<HTMLDivElement>("update-notices");
let updateNotices: UpdateNotices = { reifu: null, shikiban: null };
let updating: UpdateProduct | null = null;
let updateNoticeRequest = 0;

function currentUpdateBlockReason(product: UpdateProduct): string {
  return updateBlockReason(runningProjects.size > 0, latestSetupStateEvent?.installing_item != null, updating, product);
}

function renderUpdates(): void {
  renderUpdateNotices(updateNoticesElement, updateNotices, currentUpdateBlockReason,
    (product, version) => {
      void startUpdate(product, version).then((message) => showToast(toastContainer, message, "info"))
        .catch(reportError);
    },
    (product, version) => { void skipUpdate(product, version).then(refreshUpdates).catch(reportError); });

  document.getElementById("first-run-setup-dialog")?.dispatchEvent(new Event("updates-changed"));
}

async function refreshUpdates(): Promise<void> {
  const request = ++updateNoticeRequest;
  const next = await getUpdateNotices();
  if (request === updateNoticeRequest) {
    updateNotices = next;
    renderUpdates();
  }
}

async function startUpdate(product: UpdateProduct, version: string): Promise<string> {
  const reason = currentUpdateBlockReason(product);
  if (reason) throw new Error(reason);
  updating = product;
  renderUpdates();
  try {
    const result = await applyUpdate(product, version);
    await refreshUpdates().catch(reportError);
    return result;
  } finally {
    updating = null;
    renderUpdates();
  }
}
const cancelingRuns = new Set<string>();

const treeStore: TreeStateStore = new Map();
const reifuStore: ReifuStateStore = new Map();
const specsStore = new Map<string, ProjectSpecsState>();
let activeDetailTab: ProjectDetailTab = "progress";
const contextMenu = new ContextMenuController();
const firstRunState = createFirstRunLifecycleState();
let shikibanVersion = "";
let latestSetupStateEvent: SetupStateEvent | null = null;

function getSelectedProject(): ProjectListItem | null {
  return findSelectedProject(currentProjects, currentSelected);
}

function getEffectiveSelectedAgent(): AgentDef | null {
  if (currentConfig === null) {
    return null;
  }
  const enabled = currentConfig.agents.filter((a) => a.enabled);
  if (enabled.length === 0) {
    return null;
  }
  if (selectedAgentId !== null) {
    const found = enabled.find((a) => a.id === selectedAgentId);
    if (found !== undefined) {
      return found;
    }
  }
  return enabled[0] ?? null;
}

function rerenderStageSlotOnly(): void {
  const project = getSelectedProject();
  if (project === null || project.missing) {
    return;
  }
  const stageSlot = document.getElementById("project-stage-slot");
  if (stageSlot === null) {
    return;
  }
  const reifuState = getOrCreateProjectReifuState(reifuStore, project.path);
  const agent = getEffectiveSelectedAgent();
  const menu = document.getElementById("project-menu");
  const feature = document.querySelector<HTMLButtonElement>("#project-add-feature");
  const reason = document.getElementById("project-add-feature-reason");
  if (menu !== null && feature !== null && reason !== null) {
    menu.hidden = reifuState.statusRes?.has_reifu_config !== true;
    const message = agent === null
      ? "設定でエージェントを有効にしてください"
      : agent.prompt_args.length === 0
        ? `${agent.name} は最初の指示（prompt_args）に対応していません`
        : "";
    feature.disabled = message.length > 0;
    reason.textContent = message;
  }
  const vm = buildStageViewModel(
    reifuState.statusRes,
    agent,
    reifuState.loadingStatus,
  );
  if (runningProjects.has(normalizePathKey(project.path))) {
    vm.actionButton = null;
  }
  renderStageSlot(stageSlot, vm, {
    onNextPromptAction: (promptKind) => {
      const agent = getEffectiveSelectedAgent();
      if (agent === null) return;
      if (promptKind === "phase0") {
        showPhase0Dialog(project.path, () => handleLaunchAgent(agent.id, undefined, "phase0"));
        return;
      }
      if (promptKind === "add_feature") {
        startAddFeatureFlow(project, agent);
        return;
      }
      void handleLaunchAgent(agent.id, undefined, promptKind);
    },
    onRefreshStatus: () => {
      void refreshProjectStatus(project.path, false);
    },
    onSetupAction: (kind) => {
      switch (kind) {
        case "start_run":
        case "resume_run": {
          const status = reifuState.statusRes;
          if (status?.status) {
            showRunDialog(project.path, status.status.runner, runDefaults, () => {
              void getConfig().then((response) => { runDefaults = response.run_defaults; }).catch(reportError);
            });
          }
          break;
        }
        case "cancel_run":
          void handleRunCancel(project.path);
          break;
        case "init_reifu":
          openSetup(project.path);
          break;
        case "git_init":
          void handleGitInit(project.path);
          break;
        case "commit_design":
          showCommitDialog(project.path, () => {
            showToast(toastContainer, "設計をコミットしました", "info");
            refreshAfterWrite(project.path);
          }, {
            onPresetChanged: () => refreshAfterWrite(project.path),
            onOpenSetup: () => openFirstRunSetup(),
          });
          break;
      }
    },
  });
  const status = reifuState.statusRes;
  if (status?.has_reifu_config === true && status.reifu_available) {
    const actions = document.createElement("div");
    actions.className = "action-group";
    actions.append(dialogButton("公開前のチェック", () => showPublishCheck(project.path)));
    const key = normalizePathKey(project.path);
    const progress = runUpdates.get(key)?.progress;
    if (!runningProjects.has(key) && canInvestigate(status.stage?.stage, progress?.result)) {
      actions.append(dialogButton("原因を調べる", () => {
        const agent = getEffectiveSelectedAgent();
        const launch = agent && agent.prompt_args.length > 0
          ? async () => {
            const result = await launchAgent(agent.id, undefined, "investigate", project.path);
            showToast(toastContainer, result.name + " で調査を開始しました", "info");
          }
          : null;
        showInvestigation(project.path, progress?.secret_scan, launch, () => refreshAfterWrite(project.path));
      }));
    }
    stageSlot.append(actions);
  }
}

function refreshAfterWrite(project: string): void {
  dashboardPoller.refreshProject(project);
  if (isCurrentProject(project)) {
    handleRefreshTree(project);
    void refreshProjectStatus(project, false, true);
  }
}

function showCodexTrustWarning(message: string): void {
  showToast(toastContainer, message, "info");
}

function openSetup(dir: string | null): void {
  showSetupDialog(
    newDefaults,
    dir,
    (result) => {
      newDefaults = result.new_defaults;
      latestListRequestId++;
      applyProjectList(result.projects);
      if (result.projects.selected !== null) {
        refreshAfterWrite(result.projects.selected);
        if (dir === null) {
          // Phase 0 opens with the selected agent, so only that one is asked.
          const agent = getEffectiveSelectedAgent();
          void checkNewProjectTrust(
            result.projects.selected,
            agent === null ? null : reifuAgentName(agent),
            showCodexTrustWarning,
          ).catch(reportError);
        }
      }
    },
    refreshAfterWrite,
    () => openFirstRunSetup(),
    currentConfig?.general.workspace_dirs,
  );
}

function syncReifuAvailabilityFromSetup(report: SetupCheckReport): void {
  const reifuItem = report.items.find((item) => item.id === "reifu");
  if (reifuItem === undefined) return;
  const reifuOk = reifuItem.status === "ok";
  if (newProjectBtn.disabled === reifuOk) {
    newProjectBtn.disabled = !reifuOk;
    newProjectBtn.title = reifuOk ? "" : "reifu.exe が見つかりません";
  }
}

function handleFirstRunState(state: SetupStateEvent): void {
  if (latestSetupStateEvent !== null && state.revision <= latestSetupStateEvent.revision) return;
  latestSetupStateEvent = state;
  renderSidebarVersions(shikibanVersion, state.report);
  syncReifuAvailabilityFromSetup(state.report);
  const decision = applyFirstRunReport(firstRunState, state.report);
  renderSetupBanner(setupIncompleteBanner, state.report, openFirstRunSetup, state);
  if (decision.shouldAutoOpen) openFirstRunSetup();
  renderUpdates();
}

function openFirstRunSetup(): void {
  if (firstRunState.dialogOpen) return;
  firstRunState.startupHandled = true;
  firstRunState.dialogOpen = true;
  showFirstRunSetupDialog({
    initialState: latestSetupStateEvent,
    requiredReifuUpdate: () => updateNotices.reifu?.required ? updateNotices.reifu : null,
    updateBlockReason: () => currentUpdateBlockReason("reifu"),
    onUpdateReifu: (version) => startUpdate("reifu", version),
    onStateChange: handleFirstRunState,
    onAgentLaunched: (result) => {
      showToast(toastContainer, `${result.name} を起動しました`, "info");
    },
    onClose: () => {
      firstRunState.dialogOpen = false;
      const project = getSelectedProject();
      if (project !== null && !project.missing) {
        void refreshProjectStatus(project.path, true, true);
      }
      void getConfig().then(applyConfigResponse).catch(reportError);
    },
  });
}

async function handleGitInit(project: string): Promise<void> {
  try {
    await gitInit(project);
    showToast(toastContainer, "Git を初期化しました", "info");
    refreshAfterWrite(project);
  } catch (err) {
    showToast(toastContainer, formatError(err).text, "error");
  }
}

function rerenderReifuPanelOnly(): void {
  const project = getSelectedProject();
  if (project === null || project.missing) {
    return;
  }
  const reifuSlot = document.getElementById("project-reifu-slot");
  if (reifuSlot === null) {
    return;
  }
  const reifuState = getOrCreateProjectReifuState(reifuStore, project.path);
  renderReifuPanel(reifuSlot, reifuState, {
    onRefreshStatus: () => {
      void refreshProjectStatus(project.path, false);
    },
    onPreviewSync: () => {
      void handlePreviewSync(project.path);
    },
    onApplySync: () => {
      void handleApplySync(project.path);
    },
    onDismissSync: () => {
      reifuState.syncPreview = null;
      rerenderReifuPanelOnly();
    },
    onCheckLink: () => {
      void handleCheckLink(project.path);
    },
    onRepairLink: () => {
      void handleRepairLink(project.path);
    },
    onRequestForceLink: () => {
      reifuState.confirmForceLink = true;
      rerenderReifuPanelOnly();
    },
    onCancelForceLink: () => {
      reifuState.confirmForceLink = false;
      rerenderReifuPanelOnly();
    },
    onConfirmForceLink: () => {
      void handleForceLink(project.path);
    },
    onDismissLink: () => {
      reifuState.linkReport = null;
      reifuState.confirmForceLink = false;
      rerenderReifuPanelOnly();
    },
  }, runningProjects.has(normalizePathKey(project.path)));
}

function rerenderTreeOnly(): void {
  const project = getSelectedProject();
  if (project === null || project.missing) {
    return;
  }
  const treeBody = document.getElementById("file-tree-body");
  if (treeBody === null) {
    return;
  }
  const treeState = getOrCreateProjectTreeState(treeStore, project.path);
  renderFileTree(treeBody, project.path, treeState, {
    onToggleDir: (dirPath) => handleToggleDir(project.path, dirPath),
    onFolderContextMenu: (dirPath, x, y) => handleFolderContextMenu(dirPath, x, y),
  });
}

function getOrCreateProjectSpecsState(projectPath: string): ProjectSpecsState {
  const key = normalizePathKey(projectPath);
  const existing = specsStore.get(key);
  if (existing !== undefined) {
    return existing;
  }
  const created = createEmptySpecsState();
  specsStore.set(key, created);
  return created;
}

function rerenderWorktreeActionsOnly(): void {
  const project = getSelectedProject();
  const slot = document.getElementById("project-worktree-actions-slot");
  if (slot === null) return;
  if (project === null || project.missing) {
    slot.replaceChildren();
    slot.hidden = true;
    return;
  }
  const key = normalizePathKey(project.path);
  const overview = dashboardPoller.getOverviews().get(key)?.overview ?? null;
  const reifuState = getOrCreateProjectReifuState(reifuStore, project.path);
  const stage = reifuState.statusRes?.stage?.stage ?? overview?.stage ?? null;
  const isRunning = runningProjects.has(key) || dashboardPoller.getRunning().has(key);
  const isChatting = chatController.isProjectSending(project.path);
  const model = buildWorktreeActionsModel({
    project,
    overview,
    stage,
    isRunning,
    isChatting,
  });
  renderWorktreeActions(slot, model, {
    onMerge: () => {
      const agent = getEffectiveSelectedAgent();
      showMergeWorktreeDialog({
        project,
        selectedAgent: agent,
        onResolveMerge: async () => {
          if (agent === null) return;
          const res = await launchAgent(agent.id, undefined, "resolve_merge");
          showToast(toastContainer, `${res.name} で衝突の解消を開始しました`, "info");
        },
        onMerged: (result) => {
          const kindLabel = result.fast_forward ? "早送り" : "マージコミット";
          showToast(
            toastContainer,
            `${result.branch} を ${result.base_branch} にマージしました（${kindLabel}）`,
            "info",
          );
          void refreshProjectListIfChanged();
          dashboardPoller.refreshProject(project.path);
          dashboardPoller.refreshProject(result.base_path);
          void refreshProjectStatus(project.path, true, true);
          showRemoveWorktreeDialog({
            project,
            intro: "マージが完了しました。ワークツリーを片付けますか？",
            onRemoved: (rmResult) => {
              finishWorktreeRemoval(rmResult);
            },
          });
        },
      });
    },
    onRemove: () => {
      showRemoveWorktreeDialog({
        project,
        onRemoved: (rmResult) => {
          finishWorktreeRemoval(rmResult);
        },
      });
    },
  });
}

function finishWorktreeRemoval(result: {
  projects: ProjectListResponse;
  removed_path: string;
  base_path: string;
}): void {
  const removedKey = normalizePathKey(result.removed_path);
  treeStore.delete(removedKey);
  reifuStore.delete(removedKey);
  specsStore.delete(removedKey);
  chatController.removeProject(result.removed_path);
  latestListRequestId++;
  applyProjectList(result.projects);
  dashboardPoller.refreshProject(result.base_path);
  showToast(toastContainer, "ワークツリーを片付けました", "info");
}

function rerenderProgressOnly(): void {
  const project = getSelectedProject();
  if (project === null || project.missing) {
    return;
  }
  const slot = document.getElementById("project-progress-slot");
  if (slot === null) {
    return;
  }
  const key = normalizePathKey(project.path);
  const overview = dashboardPoller.getOverviews().get(key)?.overview ?? null;
  const localRun = runUpdates.get(key);
  const psRun = dashboardPoller.getRunning().get(key);
  const reifuState = getOrCreateProjectReifuState(reifuStore, project.path);
  const model = buildPhaseProgressModel(overview, localRun, psRun, reifuState.statusRes);
  renderProgressSection(slot, model, {
    expanded: expandedPhaseLists.has(key),
    onToggle: () => {
      if (!expandedPhaseLists.delete(key)) expandedPhaseLists.add(key);
      rerenderProgressOnly();
    },
  });
}

function rerenderSpecsOnly(): void {
  const project = getSelectedProject();
  if (project === null || project.missing) {
    return;
  }
  const panel = document.getElementById("project-tab-specs");
  if (panel === null) {
    return;
  }
  const specsState = getOrCreateProjectSpecsState(project.path);
  renderSpecsPanel(panel, specsState, {
    onSelectDoc: (docPath) => {
      void selectProjectDoc(project.path, docPath);
    },
    onRefresh: () => {
      void loadDocsForProject(project.path, true);
    },
  });
}

async function loadDocContent(
  projectPath: string,
  docPath: string,
): Promise<void> {
  const specsState = getOrCreateProjectSpecsState(projectPath);
  const reqGen = ++specsState.contentGeneration;
  specsState.selectedPath = docPath;
  specsState.contentLoading = true;
  specsState.contentError = null;
  if (isCurrentProject(projectPath)) {
    rerenderSpecsOnly();
  }
  try {
    const text = await readProjectDoc(docPath);
    if (specsState.contentGeneration !== reqGen) return;
    specsState.content = text;
    specsState.contentError = null;
  } catch (err) {
    if (specsState.contentGeneration !== reqGen) return;
    specsState.content = null;
    specsState.contentError = formatError(err).text;
  } finally {
    if (specsState.contentGeneration === reqGen) {
      specsState.contentLoading = false;
      if (isCurrentProject(projectPath)) {
        rerenderSpecsOnly();
      }
    }
  }
}

async function loadDocsForProject(projectPath: string, force = false): Promise<void> {
  const specsState = getOrCreateProjectSpecsState(projectPath);
  if (specsState.loading && !force) return;
  const reqGen = ++specsState.listGeneration;
  specsState.loading = true;
  specsState.error = null;
  if (isCurrentProject(projectPath)) {
    rerenderSpecsOnly();
  }
  const key = normalizePathKey(projectPath);
  const activePhase = getActivePhaseName(
    runUpdates.get(key),
    dashboardPoller.getRunning().get(key),
  );
  try {
    const listing = await listProjectDocs(activePhase);
    if (specsState.listGeneration !== reqGen) return;
    if (normalizePathKey(listing.project) !== key) return;
    specsState.listing = listing;
    specsState.error = null;
    const prevSelected = specsState.selectedPath;
    const stillExists =
      prevSelected !== null && listing.docs.some((doc) => doc.path === prevSelected);
    const nextSelected = stillExists
      ? prevSelected
      : (listing.default_doc ?? listing.docs[0]?.path ?? null);
    specsState.selectedPath = nextSelected;
    if (nextSelected !== null) {
      if (force || nextSelected !== prevSelected || specsState.content === null) {
        specsState.scrollTop = nextSelected !== prevSelected ? 0 : specsState.scrollTop;
        void loadDocContent(projectPath, nextSelected);
      }
    } else {
      specsState.content = null;
      specsState.contentError = null;
    }
  } catch (err) {
    if (specsState.listGeneration !== reqGen) return;
    specsState.error = formatError(err).text;
  } finally {
    if (specsState.listGeneration === reqGen) {
      specsState.loading = false;
      if (isCurrentProject(projectPath)) {
        rerenderSpecsOnly();
      }
    }
  }
}

async function selectProjectDoc(projectPath: string, docPath: string): Promise<void> {
  const specsState = getOrCreateProjectSpecsState(projectPath);
  if (specsState.selectedPath === docPath && specsState.content !== null && !specsState.contentError) {
    return;
  }
  specsState.scrollTop = 0;
  await loadDocContent(projectPath, docPath);
}

function handleSelectTab(tab: ProjectDetailTab): void {
  const project = getSelectedProject();
  if (project === null || project.missing) return;
  const specsState = getOrCreateProjectSpecsState(project.path);
  const specsPanel = document.getElementById("project-tab-specs");
  if (activeDetailTab === "specs" && specsPanel !== null) {
    saveSpecsScroll(specsPanel, specsState);
  }
  activeDetailTab = tab;
  applyProjectTabVisibility(projectDetailEl, tab);
  if (tab === "specs") {
    if (specsPanel !== null) {
      restoreSpecsScroll(specsPanel, specsState);
    }
    if (specsState.listing === null && !specsState.loading) {
      void loadDocsForProject(project.path);
    }
  }
}

function renderDetail(project: ProjectListItem | null): void {
  contextMenu.close();
  const prevSpecsPanel = document.getElementById("project-tab-specs");
  if (currentSelected !== null && prevSpecsPanel !== null) {
    saveSpecsScroll(prevSpecsPanel, getOrCreateProjectSpecsState(currentSelected));
  }
  const treeState =
    project !== null && !project.missing
      ? getOrCreateProjectTreeState(treeStore, project.path)
      : null;

  renderProjectView(
    projectDetailEl,
    {
      project,
      config: currentConfig,
      selectedAgentId,
      treeState,
      activeTab: activeDetailTab,
    },
    {
      onSelectAgent: (agentId) => {
        selectedAgentId = agentId;
        rerenderStageSlotOnly();
        void setDefaultAgent(agentId).catch((err: unknown) => {
          showToast(toastContainer, formatError(err).text, "error");
        });
      },
      onAddFeature: () => {
        const agent = getEffectiveSelectedAgent();
        if (agent !== null && agent.prompt_args.length > 0 && project !== null) {
          const reifuState = getOrCreateProjectReifuState(reifuStore, project.path);
          if (reifuState.statusRes?.stage?.stage === "done") {
            startAddFeatureFlow(project, agent);
          } else {
            void handleLaunchAgent(agent.id, undefined, "add_feature");
          }
        }
      },
      onLaunchAgent: (agentId, dir) => {
        void handleLaunchAgent(agentId, dir);
      },
      onOpenEditor: (editorId) => {
        void handleOpenEditor(editorId);
      },
      onToggleDir: (dirPath) => {
        if (project !== null) {
          handleToggleDir(project.path, dirPath);
        }
      },
      onRefreshTree: () => {
        if (project !== null) {
          handleRefreshTree(project.path);
        }
      },
      onFolderContextMenu: (dirPath, x, y) => {
        handleFolderContextMenu(dirPath, x, y);
      },
      onSelectTab: (tab) => {
        handleSelectTab(tab);
      },
    },
  );

  if (project !== null && !project.missing && treeState !== null) {
    rerenderStageSlotOnly();
    rerenderWorktreeActionsOnly();
    rerenderProgressOnly();
    rerenderReifuPanelOnly();
    rerenderRunOnly();
    rerenderSpecsOnly();
    rerenderProjectCommandsOnly();
    rerenderAppIconOnly();
    void refreshProjectStatus(project.path, true);
    if (activeDetailTab === "specs") {
      const specsState = getOrCreateProjectSpecsState(project.path);
      if (specsState.listing === null && !specsState.loading) {
        void loadDocsForProject(project.path);
      }
    }

    const rootKey = normalizePathKey(project.path);
    if (currentConfig?.general.show_details && !treeState.listings.has(rootKey) && !treeState.loading.has(rootKey)) {
      void loadDirForProject(project.path, project.path);
    }
  }
}

onAgentLimitsChanged(() => {
  if (currentConfig !== null) {
    applyAgentLimits(projectDetailEl, currentConfig.agents.filter((agent) => agent.enabled));
  }
});

async function refreshProjectStatus(
  projectPath: string,
  silentError: boolean,
  force = false,
): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.loadingStatus && !force) {
    return;
  }
  const reqGen = ++reifuState.statusGeneration;
  reifuState.loadingStatus = true;
  if (isCurrentProject(projectPath)) {
    rerenderStageSlotOnly();
    rerenderReifuPanelOnly();
  }

  try {
    const res = await getProjectStatus();
    if (reifuState.statusGeneration !== reqGen) {
      return;
    }
    if (res.status) {
      // 上限はアカウントごとなので、どのプロジェクトで読んだ値でも全体に使う。
      setAgentLimits(res.status.agent_limits);
    }
    if (normalizePathKey(res.project) === normalizePathKey(projectPath)) {
      reifuState.statusRes = res;
      if (res.status_error !== null && !silentError) {
        const formatted = formatError(res.status_error);
        showToast(toastContainer, formatted.text, "error");
      }
    }
  } catch (err) {
    if (reifuState.statusGeneration !== reqGen) {
      return;
    }
    if (!silentError) {
      const formatted = formatError(err);
      showToast(toastContainer, formatted.text, "error");
    }
  } finally {
    if (reifuState.statusGeneration === reqGen) {
      reifuState.loadingStatus = false;
      if (isCurrentProject(projectPath)) {
        rerenderStageSlotOnly();
        rerenderWorktreeActionsOnly();
        rerenderProgressOnly();
        rerenderReifuPanelOnly();
      }
      void refreshProjectCommands(projectPath);
      void refreshAppIcon(projectPath);
    }
  }
}

/** プロジェクトごとの「作ったプログラム」のボタンと最新インストーラー（016・021）。段階を読み直すたびに読み直す。 */
const projectCommandsCache = new Map<string, { commands: ProjectCommand[]; installer: ProjectInstaller | null }>();

async function refreshProjectCommands(projectPath: string): Promise<void> {
  const [commands, installer] = await Promise.all([
    projectCommands(projectPath).catch((): ProjectCommand[] => []),
    projectInstaller(projectPath).catch((): ProjectInstaller | null => null),
  ]);
  projectCommandsCache.set(normalizePathKey(projectPath), { commands, installer });
  if (isCurrentProject(projectPath)) rerenderProjectCommandsOnly();
}

/** プロジェクトごとのアイコン（017）。ts-electron でなければ null。 */
const appIconCache = new Map<string, ProjectIcon | null>();
let replacingIcon = false;

async function refreshAppIcon(projectPath: string): Promise<void> {
  let state: ProjectIcon | null = null;
  try {
    state = await projectIcon(projectPath);
  } catch {
    // 選択が変わった・読めないときは出さない。
  }
  appIconCache.set(normalizePathKey(projectPath), state);
  if (isCurrentProject(projectPath)) rerenderAppIconOnly();
}

function rerenderAppIconOnly(): void {
  const slot = document.getElementById("project-icon-slot");
  const project = getSelectedProject();
  if (slot === null || project === null) return;
  renderAppIcon(slot, appIconCache.get(normalizePathKey(project.path)) ?? null, replacingIcon, () => {
    void handleReplaceIcon(project.path);
  });
}

async function handleReplaceIcon(projectPath: string): Promise<void> {
  try {
    const path = await pickIconFile();
    if (path === null) return;
    replacingIcon = true;
    rerenderAppIconOnly();
    const icon = await replaceAppIcon(projectPath, path);
    appIconCache.set(normalizePathKey(projectPath), { icon, problem: null });
    showToast(toastContainer, ICON_REPLACED, "info");
  } catch (err) {
    showToast(toastContainer, formatError(err).text, "error");
  } finally {
    replacingIcon = false;
    if (isCurrentProject(projectPath)) rerenderAppIconOnly();
  }
}

function rerenderProjectCommandsOnly(): void {
  const slot = document.getElementById("project-commands-slot");
  const project = getSelectedProject();
  if (slot === null || project === null) return;
  const cached = projectCommandsCache.get(normalizePathKey(project.path));
  renderProjectCommands(
    slot,
    cached?.commands ?? [],
    (step) => {
      void runProjectCommand(project.path, step)
        .then((res) => showToast(toastContainer, projectCommandToast(res.name), "info"))
        .catch((err: unknown) => showToast(toastContainer, formatError(err).text, "error"));
    },
    cached?.installer ?? null,
    () => {
      void openProjectInstallerFolder(project.path)
        .then((name) => showToast(toastContainer, installerOpenedToast(name), "info"))
        .catch((err: unknown) => {
          showToast(toastContainer, formatError(err).text, "error");
          void refreshProjectCommands(project.path);
        });
    },
  );
}

function matchesReportProject(reportRoot: string, projectPath: string): boolean {
  return (
    reportRoot.length === 0 ||
    normalizePathKey(reportRoot) === normalizePathKey(projectPath)
  );
}

async function handlePreviewSync(projectPath: string): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.busyOp !== null) {
    return;
  }
  reifuState.busyOp = "sync_preview";
  if (isCurrentProject(projectPath)) {
    rerenderReifuPanelOnly();
  }
  try {
    const report = await reifuSync(false);
    if (matchesReportProject(report.root, projectPath)) {
      reifuState.syncPreview = report;
    }
    if (hasSyncAlerts(report)) {
      const alertText =
        report.warnings.length > 0
          ? `sync の確認で警告が ${report.warnings.length} 件あります`
          : "sync の確認で外部変更（DRIFTED / CONFLICT）が検出されました";
      showToast(toastContainer, alertText, "warning");
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    reifuState.busyOp = null;
    if (isCurrentProject(projectPath)) {
      rerenderReifuPanelOnly();
    }
  }
}

async function handleApplySync(projectPath: string): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.busyOp !== null) {
    return;
  }
  reifuState.busyOp = "sync_apply";
  if (isCurrentProject(projectPath)) {
    rerenderReifuPanelOnly();
  }
  try {
    const report = await reifuSync(true);
    const alerted = hasSyncAlerts(report);
    if (matchesReportProject(report.root, projectPath)) {
      reifuState.syncPreview = alerted ? report : null;
    }
    const summaryText = alerted
      ? report.warnings.length > 0
        ? `sync の適用で警告・競合が検出されました（変更 ${report.changed_paths.length} 件、警告 ${report.warnings.length} 件）`
        : `sync の適用で外部変更（DRIFTED / CONFLICT）が検出されました（変更 ${report.changed_paths.length} 件）`
      : `sync を適用しました（変更 ${report.changed_paths.length} 件）`;
    showToast(toastContainer, summaryText, alerted ? "warning" : "info");
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    reifuState.busyOp = null;
    if (isCurrentProject(projectPath)) {
      rerenderReifuPanelOnly();
      void refreshProjectStatus(projectPath, true, true);
    }
  }
}

async function handleCheckLink(projectPath: string): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.busyOp !== null) {
    return;
  }
  reifuState.busyOp = "link_check";
  reifuState.confirmForceLink = false;
  if (isCurrentProject(projectPath)) {
    rerenderReifuPanelOnly();
  }
  try {
    const report = await reifuLink("check");
    if (matchesReportProject(report.root, projectPath)) {
      reifuState.linkReport = report;
    }
    if (report.has_issues) {
      showToast(
        toastContainer,
        "link 検査で問題が見つかりました。「修復」または「強制再構築」を実行してください",
        "warning",
      );
    } else {
      showToast(toastContainer, "link 検査: 問題は見つかりませんでした", "info");
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    reifuState.busyOp = null;
    if (isCurrentProject(projectPath)) {
      rerenderReifuPanelOnly();
    }
  }
}

async function handleRepairLink(projectPath: string): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.busyOp !== null) {
    return;
  }
  reifuState.busyOp = "link_repair";
  reifuState.confirmForceLink = false;
  if (isCurrentProject(projectPath)) {
    rerenderReifuPanelOnly();
  }
  try {
    const report = await reifuLink("repair");
    if (matchesReportProject(report.root, projectPath)) {
      reifuState.linkReport = report;
    }
    showToast(
      toastContainer,
      report.has_issues
        ? "link を修復しましたが、一部の問題が残っています"
        : "link を修復しました",
      report.has_issues ? "warning" : "info",
    );
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    reifuState.busyOp = null;
    if (isCurrentProject(projectPath)) {
      rerenderReifuPanelOnly();
      void refreshProjectStatus(projectPath, true, true);
    }
  }
}

async function handleForceLink(projectPath: string): Promise<void> {
  const reifuState = getOrCreateProjectReifuState(reifuStore, projectPath);
  if (reifuState.busyOp !== null) {
    return;
  }
  reifuState.busyOp = "link_force";
  if (isCurrentProject(projectPath)) {
    rerenderReifuPanelOnly();
  }
  try {
    const report = await reifuLink("force");
    if (matchesReportProject(report.root, projectPath)) {
      reifuState.linkReport = report;
    }
    reifuState.confirmForceLink = false;
    showToast(
      toastContainer,
      report.has_issues
        ? "link を強制再構築しましたが、一部の問題が残っています"
        : "link を強制再構築しました",
      report.has_issues ? "warning" : "info",
    );
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    reifuState.busyOp = null;
    if (isCurrentProject(projectPath)) {
      rerenderReifuPanelOnly();
      void refreshProjectStatus(projectPath, true, true);
    }
  }
}

async function loadDirForProject(projectPath: string, dirPath: string): Promise<void> {
  const treeState = getOrCreateProjectTreeState(treeStore, projectPath);
  const requestGen = treeState.generation;
  markDirLoading(treeState, dirPath);
  if (isCurrentProject(projectPath)) {
    rerenderTreeOnly();
  }

  try {
    const listing = await listDir(dirPath);
    if (treeState.generation !== requestGen) {
      return;
    }
    if (!isCurrentProject(projectPath)) {
      clearDirLoading(treeState, dirPath);
      return;
    }
    applyDirListing(treeState, listing, dirPath);
  } catch (err) {
    if (treeState.generation !== requestGen) {
      return;
    }
    if (!isCurrentProject(projectPath)) {
      clearDirLoading(treeState, dirPath);
      return;
    }
    const formatted = formatError(err);
    markDirError(treeState, dirPath, formatted.text);
    showToast(toastContainer, formatted.text, "error");
  }

  if (isCurrentProject(projectPath)) {
    rerenderTreeOnly();
  }
}

function isCurrentProject(projectPath: string): boolean {
  return (
    currentSelected !== null &&
    normalizePathKey(currentSelected) === normalizePathKey(projectPath)
  );
}

function handleToggleDir(projectPath: string, dirPath: string): void {
  const treeState = getOrCreateProjectTreeState(treeStore, projectPath);
  const { shouldLoad } = toggleDirExpanded(treeState, dirPath);
  rerenderTreeOnly();
  if (shouldLoad) {
    void loadDirForProject(projectPath, dirPath);
  }
}

function handleRefreshTree(projectPath: string): void {
  const treeState = getOrCreateProjectTreeState(treeStore, projectPath);
  // 既に展開されていたディレクトリの元パスをキャッシュから回収しておく
  const expandedPaths: string[] = [];
  for (const listing of treeState.listings.values()) {
    for (const entry of listing.entries) {
      if (entry.is_dir && !entry.outside_root && treeState.expanded.has(normalizePathKey(entry.path))) {
        expandedPaths.push(entry.path);
      }
    }
  }
  clearProjectTreeListings(treeState);
  rerenderTreeOnly();
  void loadDirForProject(projectPath, projectPath);
  for (const dirPath of expandedPaths) {
    void loadDirForProject(projectPath, dirPath);
  }
}

function handleFolderContextMenu(dirPath: string, clientX: number, clientY: number): void {
  if (currentConfig === null) {
    return;
  }
  const items = buildFolderContextMenuItems(currentConfig.agents, dirPath);
  contextMenu.open(clientX, clientY, items, (item) => {
    void handleLaunchAgent(item.agentId, item.targetDir);
  });
}

function startAddFeatureFlow(project: ProjectListItem, agent: AgentDef): void {
  if (!shouldOpenAddFeatureDialog(project, currentProjects)) {
    void handleLaunchAgent(agent.id, undefined, "add_feature");
    return;
  }
  showAddFeatureDialog({
    project,
    onStartInCurrent: () => handleLaunchAgent(agent.id, undefined, "add_feature"),
    onWorktreeCreated: async (result) => {
      if (result.warning) {
        showToast(toastContainer, result.warning, "warning");
      }
      try {
        const reqId = ++latestListRequestId;
        const updated = await selectProject(result.path);
        if (reqId === latestListRequestId) {
          applyProjectList(updated);
        }
      } catch (err) {
        showToast(toastContainer, formatError(err).text, "error");
        return;
      }
      await handleLaunchAgent(agent.id, undefined, "add_feature");
    },
  });
}

async function handleLaunchAgent(
  agentId: string,
  dir?: string,
  prompt?: PromptKind,
): Promise<void> {
  try {
    const res = await launchAgent(agentId, dir, prompt);
    selectedAgentId = agentId;
    const selectEl = document.getElementById("agent-select") as HTMLSelectElement | null;
    if (selectEl !== null && selectEl.value !== agentId) {
      selectEl.value = agentId;
    }
    rerenderStageSlotOnly();
    const label =
      prompt === "phase0"
        ? `${res.name} で Phase 0 を開始しました`
        : prompt === "add_feature"
          ? `${res.name} で機能追加を開始しました`
          : `${res.name} を起動しました`;
    showToast(toastContainer, label, "info");
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

async function handleOpenEditor(editorId: string): Promise<void> {
  try {
    const res = await openInEditor(editorId);
    showToast(toastContainer, `${res.name} で開きました`, "info");
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

function applyProjectList(response: ProjectListResponse): void {
  const prevKey = currentSelected !== null ? normalizePathKey(currentSelected) : null;
  const nextKey = response.selected !== null ? normalizePathKey(response.selected) : null;
  if (prevKey !== nextKey) {
    activeDetailTab = "progress";
  }
  currentProjects = response.projects;
  currentSelected = response.selected;
  dashboardPoller.setProjects(response.projects);
  const selectedItem = getSelectedProject();
  chatController.setProject(selectedItem !== null && !selectedItem.missing ? selectedItem.path : null);
  renderProjectRows();
  renderDetail(selectedItem);
  rerenderChat();
}

function renderProjectRows(): void {
  const rows = buildProjectRows(currentProjects, currentSelected, {
    localRuns: runUpdates,
    psRuns: dashboardPoller.getRunning(),
    overviews: dashboardPoller.getOverviews(),
    collapsedGroups,
  });
  projectCountsEl.textContent = formatProjectCounts(rows);
  renderProjectList(projectListEl, rows, {
    onSelect: (path) => {
      void handleSelectProject(path);
    },
    onRemove: (path, memberPaths) => {
      void handleRemoveProject(path, memberPaths);
    },
    onToggleGroup: (groupKey) => {
      if (collapsedGroups.has(groupKey)) {
        collapsedGroups.delete(groupKey);
      } else {
        collapsedGroups.add(groupKey);
      }
      renderProjectRows();
    },
  });
}

async function refreshProjectListIfChanged(): Promise<void> {
  if (focusListRefreshInFlight) {
    return;
  }
  focusListRefreshInFlight = true;
  const baseReqId = latestListRequestId;
  try {
    const next = await listProjects();
    if (baseReqId !== latestListRequestId) {
      return;
    }
    if (isSameProjectListResponse(currentProjects, currentSelected, next)) {
      return;
    }
    applyProjectList(next);
  } catch {
    // Keep existing list on transient refresh errors.
  } finally {
    focusListRefreshInFlight = false;
  }
}

async function handleAddProject(): Promise<void> {
  if (addProjectBtn.disabled) {
    return;
  }
  addProjectBtn.disabled = true;
  try {
    const folder = await pickProjectFolder();
    if (folder === null) {
      return;
    }
    const reqId = ++latestListRequestId;
    const updated = await addProject(folder);
    if (reqId === latestListRequestId) {
      applyProjectList(updated);
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  } finally {
    addProjectBtn.disabled = false;
  }
}

async function handleSelectProject(path: string): Promise<void> {
  const reqId = ++latestListRequestId;
  try {
    const updated = await selectProject(path);
    if (reqId === latestListRequestId) {
      applyProjectList(updated);
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

async function handleRemoveProject(
  path: string,
  memberPaths?: readonly string[],
): Promise<void> {
  const reqId = ++latestListRequestId;
  const pathsToClean =
    memberPaths !== undefined && memberPaths.length > 0 ? memberPaths : [path];
  try {
    // 会話が画面から消えるので、動いているチャットを先に止める。
    await Promise.all(
      pathsToClean.flatMap((memberPath) => [
        chatCancel(memberPath, "claude"),
        chatCancel(memberPath, "antigravity"),
      ]),
    );
    const updated = await removeProject(path);
    for (const memberPath of pathsToClean) {
      const key = normalizePathKey(memberPath);
      treeStore.delete(key);
      reifuStore.delete(key);
      specsStore.delete(key);
      chatController.removeProject(memberPath);
    }
    if (reqId === latestListRequestId) {
      applyProjectList(updated);
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

function reportError(error: unknown): void {
  showToast(toastContainer, formatError(error).text, "error");
}

async function handleRunCancel(project: string): Promise<void> {
  const key = normalizePathKey(project);
  if (cancelingRuns.has(key)) return;
  cancelingRuns.add(key);
  rerenderRunOnly();
  try {
    await cancelRun(project);
  } catch (error) {
    cancelingRuns.delete(key);
    rerenderRunOnly();
    reportError(error);
  }
}

function rerenderRunOnly(): void {
  const slot = document.getElementById("project-run-slot");
  if (slot === null || currentSelected === null) return;
  const project = currentSelected;
  const key = normalizePathKey(project);
  renderRunView(
    slot,
    runUpdates.get(key),
    cancelingRuns.has(key),
    () => {
      void handleRunCancel(project);
    },
    dashboardPoller.getRunning().get(key),
  );
}

function handleRunUpdate(update: RunUpdate): void {
  const key = normalizePathKey(update.project);
  const wasRunning = runningProjects.has(key);
  runUpdates.set(key, update);
  if (update.running) {
    runningProjects.add(key);
  } else {
    runningProjects.delete(key);
    cancelingRuns.delete(key);
  }
  if (wasRunning !== update.running) renderUpdates();
  if (wasRunning && !update.running) {
    dashboardPoller.onRunFinished(update.project);
  }
  renderProjectRows();
  if (wasRunning !== update.running || !update.running) {
    // Invalidate the cached stage for projects that are refreshed on their next selection.
    const state = getOrCreateProjectReifuState(reifuStore, update.project);
    state.statusGeneration++;
    state.loadingStatus = false;
    state.statusRes = null;
    if (isCurrentProject(update.project)) {
      void refreshProjectStatus(update.project, true, true);
      if (!update.running) handleRefreshTree(update.project);
    }
  }
  if (isCurrentProject(update.project)) {
    rerenderWorktreeActionsOnly();
    rerenderProgressOnly();
    rerenderRunOnly();
    rerenderChat();
  }
}

function applyConfigResponse(response: ConfigResponse): void {
  currentConfig = response.config;
  newDefaults = response.new_defaults;
  runDefaults = response.run_defaults;
  newProjectBtn.disabled = !response.reifu_available;
  newProjectBtn.title = response.reifu_available ? "" : "reifu.exe が見つかりません";
  selectedAgentId = resolveDefaultAgentId(response.config.agents, response.default_agent);
  configErrorBanner.hidden = response.config_error === null;
  configErrorBanner.textContent = response.config_error === null
    ? "" : `設定ファイルの読み込みエラー: ${response.config_error}（${response.config_path}）`;
  stateWarningBanner.hidden = response.state_warning === null;
  stateWarningBanner.textContent = response.state_warning ?? "";
}

async function refreshAfterConfig(response: ConfigResponse): Promise<void> {
  applyConfigResponse(response);
  if (response.config_error !== null) return;
  treeStore.clear();
  reifuStore.clear();
  specsStore.clear();
  const reqId = ++latestListRequestId;
  const projects = await listProjects();
  if (reqId === latestListRequestId) applyProjectList(projects);
}

function confirmClose(): void {
  if (document.getElementById("run-close-confirm") !== null) return;
  const dialog = openDialog("実行中のランを中止しますか？");
  dialog.id = "run-close-confirm";
  const cancel = dialogButton("キャンセル", () => dialog.close());
  const message = dialogText("p", "実行中のランがあります。中止して終了しますか？");
  const exit = dialogButton("ランを中止して終了", () => {
    exit.disabled = cancel.disabled = true;
    message.textContent = "ランを中止しています…";
    void cancelRunsAndExit().catch((error: unknown) => {
      exit.disabled = cancel.disabled = false;
      message.textContent = formatError(error).text;
    });
  }, true);
  dialog.addEventListener("cancel", (event) => { if (exit.disabled) event.preventDefault(); });
  const footer = document.createElement("footer");
  footer.append(cancel, exit);
  dialog.append(dialogText("h2", "shikiban を終了"), message, footer);
  cancel.focus();
}

async function init(): Promise<void> {
  void getVersion().then((version) => {
    shikibanVersion = version;
    renderSidebarVersions(version, latestSetupStateEvent?.report);
  }).catch(reportError);
  await Promise.all([
    onRunUpdated(handleRunUpdate),
    onRunCloseRequested(confirmClose),
    onRunWarning(reportError),
    onCodexTrustWarning(showCodexTrustWarning),
    onConfigChanged((response) => { void refreshAfterConfig(response).catch(reportError); }),
    onSetupState(handleFirstRunState),
    onUpdatesChanged(() => { void refreshUpdates().catch(reportError); }),
    onChatEvent((event) => { chatController.handleEvent(event); }),
  ]).catch(reportError);
  applyChatLayout();
  rerenderChat();
  chatReopenBtn.addEventListener("click", () => {
    chatLayout = { ...chatLayout, collapsed: false };
    applyChatLayout();
  });
  window.addEventListener("resize", () => {
    const next = computeChatLayoutState(window.innerWidth, chatLayout);
    if (next !== chatLayout) {
      chatLayout = next;
      applyChatLayout();
    }
  });
  settingsBtn.addEventListener("click", () => {
    void getConfig().then((response) => showSettings(response, () => openFirstRunSetup(), checkShikibanUpdate, () => ({ shikiban: shikibanVersion, setup: latestSetupStateEvent?.report }))).catch(reportError);
  });
  newProjectBtn.addEventListener("click", () => openSetup(null));
  addProjectBtn.addEventListener("click", () => {
    void handleAddProject();
  });

  window.addEventListener("focus", () => {
    void refreshProjectListIfChanged();
    dashboardPoller.onWindowFocus();
    const project = getSelectedProject();
    if (project !== null && !project.missing) {
      void refreshProjectStatus(project.path, true, true);
    }
  });
  document.addEventListener("visibilitychange", () => {
    dashboardPoller.setVisible(!document.hidden);
  });
  dashboardPoller.setVisible(!document.hidden);

  try {
    applyConfigResponse(await getConfig());
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }

  void refreshUpdates().catch(reportError);

  // 起動時のセットアップ確認がイベント購読より先に終わっていた場合も取りこぼさない。
  void setupGetStatus()
    .then((cached) => {
      if (cached !== null) {
        handleFirstRunState(cached);
      }
    })
    .catch(reportError);

  try {
    const reqId = ++latestListRequestId;
    const projectsRes = await listProjects();
    if (reqId === latestListRequestId) {
      applyProjectList(projectsRes);
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

void init();
