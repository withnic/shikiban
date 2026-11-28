import "./styles.css";
import {
  type Config,
  type ProjectListItem,
  type ProjectListResponse,
  addProject,
  getConfig,
  launchAgent,
  listDir,
  listProjects,
  openInEditor,
  pickProjectFolder,
  removeProject,
  selectProject,
} from "./api";
import { ContextMenuController, buildFolderContextMenuItems } from "./context_menu";
import { renderProjectView, resolveDefaultAgentId } from "./project_view";
import {
  buildProjectRows,
  findSelectedProject,
  normalizePathKey,
  renderProjectList,
} from "./projects";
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
const addProjectBtn = getRequiredElement<HTMLButtonElement>("add-project-btn");
const projectListEl = getRequiredElement<HTMLUListElement>("project-list");
const projectDetailEl = getRequiredElement<HTMLElement>("project-detail");
const toastContainer = getRequiredElement<HTMLDivElement>("toast-container");

let currentConfig: Config | null = null;
let selectedAgentId: string | null = null;
let currentProjects: ProjectListItem[] = [];
let currentSelected: string | null = null;
let latestListRequestId = 0;

const treeStore: TreeStateStore = new Map();
const contextMenu = new ContextMenuController();

function getSelectedProject(): ProjectListItem | null {
  return findSelectedProject(currentProjects, currentSelected);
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

function renderDetail(project: ProjectListItem | null): void {
  contextMenu.close();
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
    },
    {
      onSelectAgent: (agentId) => {
        selectedAgentId = agentId;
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
    },
  );

  if (project !== null && !project.missing && treeState !== null) {
    const rootKey = normalizePathKey(project.path);
    if (!treeState.listings.has(rootKey) && !treeState.loading.has(rootKey)) {
      void loadDirForProject(project.path, project.path);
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

async function handleLaunchAgent(agentId: string, dir?: string): Promise<void> {
  try {
    const res = await launchAgent(agentId, dir);
    selectedAgentId = agentId;
    const selectEl = document.getElementById("agent-select") as HTMLSelectElement | null;
    if (selectEl !== null && selectEl.value !== agentId) {
      selectEl.value = agentId;
    }
    showToast(toastContainer, `${res.name} を起動しました`, "info");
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
  currentProjects = response.projects;
  currentSelected = response.selected;
  const rows = buildProjectRows(currentProjects, currentSelected);
  renderProjectList(projectListEl, rows, {
    onSelect: (path) => {
      void handleSelectProject(path);
    },
    onRemove: (path) => {
      void handleRemoveProject(path);
    },
  });
  renderDetail(findSelectedProject(currentProjects, currentSelected));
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

async function handleRemoveProject(path: string): Promise<void> {
  const reqId = ++latestListRequestId;
  try {
    const updated = await removeProject(path);
    treeStore.delete(normalizePathKey(path));
    if (reqId === latestListRequestId) {
      applyProjectList(updated);
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }
}

async function init(): Promise<void> {
  addProjectBtn.addEventListener("click", () => {
    void handleAddProject();
  });

  try {
    const cfgRes = await getConfig();
    currentConfig = cfgRes.config;
    selectedAgentId = resolveDefaultAgentId(cfgRes.config.agents, cfgRes.default_agent);

    if (cfgRes.config_error !== null) {
      configErrorBanner.hidden = false;
      configErrorBanner.textContent = `設定ファイルの読み込みエラー（既定値で動作中）: ${cfgRes.config_error}（${cfgRes.config_path}）`;
    } else {
      configErrorBanner.hidden = true;
    }

    if (cfgRes.state_warning !== null) {
      stateWarningBanner.hidden = false;
      stateWarningBanner.textContent = cfgRes.state_warning;
    } else {
      stateWarningBanner.hidden = true;
    }
  } catch (err) {
    const formatted = formatError(err);
    showToast(toastContainer, formatted.text, "error");
  }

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
