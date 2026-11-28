import "./styles.css";
import {
  type ProjectListItem,
  type ProjectListResponse,
  addProject,
  getConfig,
  listProjects,
  pickProjectFolder,
  removeProject,
  selectProject,
} from "./api";
import { buildProjectRows, findSelectedProject, renderProjectList } from "./projects";
import { formatError, showToast } from "./toast";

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

let currentProjects: ProjectListItem[] = [];
let currentSelected: string | null = null;
let latestListRequestId = 0;

function renderDetail(project: ProjectListItem | null): void {
  projectDetailEl.replaceChildren();

  if (project === null) {
    const empty = document.createElement("p");
    empty.className = "project-detail-empty";
    empty.textContent = "左の一覧からプロジェクトを選択してください。";
    projectDetailEl.appendChild(empty);
    return;
  }

  const title = document.createElement("h2");
  title.className = "project-detail-title";
  title.textContent = project.name;

  const path = document.createElement("p");
  path.className = "project-detail-path";
  path.textContent = project.path;

  projectDetailEl.append(title, path);

  if (project.missing) {
    const notice = document.createElement("div");
    notice.className = "project-detail-missing";
    notice.textContent =
      "このフォルダーが見つかりません。移動・削除された場合は「一覧から外す」で登録を解除できます。";
    projectDetailEl.appendChild(notice);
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
