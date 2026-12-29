import type { ProjectListItem } from "./api";

export interface ProjectRowViewModel {
  path: string;
  name: string;
  preset?: string;
  registered: boolean;
  missing: boolean;
  isSelected: boolean;
  badgeText: string | null;
  badgeKind: "missing" | "workspace" | "running" | null;
  canRemove: boolean;
}

export function normalizePathKey(path: string): string {
  let normalized = path.replaceAll("/", "\\");
  while (normalized.length > 3 && normalized.endsWith("\\")) {
    normalized = normalized.slice(0, -1);
  }
  return normalized.toLowerCase();
}

export function buildProjectRows(
  projects: readonly ProjectListItem[],
  selectedPath: string | null,
  runningProjects: ReadonlySet<string> = new Set(),
): ProjectRowViewModel[] {
  const selectedKey = selectedPath !== null ? normalizePathKey(selectedPath) : null;

  return projects.map((project) => {
    const isSelected = selectedKey !== null && normalizePathKey(project.path) === selectedKey;
    let badgeText: string | null = null;
    let badgeKind: "missing" | "workspace" | "running" | null = null;
    if (runningProjects.has(normalizePathKey(project.path))) {
      badgeText = "実行中";
      badgeKind = "running";
    } else if (project.missing) {
      badgeText = "見つからない";
      badgeKind = "missing";
    } else if (!project.registered) {
      badgeText = "ワークスペース";
      badgeKind = "workspace";
    }
    return {
      path: project.path,
      name: project.name,
      ...(project.preset ? { preset: project.preset } : {}),
      registered: project.registered,
      missing: project.missing,
      isSelected,
      badgeText,
      badgeKind,
      canRemove: project.registered,
    };
  });
}

export function findSelectedProject(
  projects: readonly ProjectListItem[],
  selectedPath: string | null,
): ProjectListItem | null {
  if (selectedPath === null) {
    return null;
  }
  const selectedKey = normalizePathKey(selectedPath);
  return projects.find((p) => normalizePathKey(p.path) === selectedKey) ?? null;
}

export interface ProjectListCallbacks {
  onSelect: (path: string) => void;
  onRemove: (path: string) => void;
}

export function renderProjectList(
  listEl: HTMLElement,
  rows: readonly ProjectRowViewModel[],
  callbacks: ProjectListCallbacks,
): void {
  listEl.replaceChildren();

  if (rows.length === 0) {
    const empty = document.createElement("li");
    empty.className = "project-empty";
    empty.textContent = "プロジェクトがありません。「フォルダーを追加」から追加してください。";
    listEl.appendChild(empty);
    return;
  }

  for (const row of rows) {
    const li = document.createElement("li");
    li.className = row.isSelected ? "project-item selected" : "project-item";

    const selectBtn = document.createElement("button");
    selectBtn.type = "button";
    selectBtn.className = "project-item-main";
    selectBtn.addEventListener("click", () => callbacks.onSelect(row.path));

    const titleRow = document.createElement("div");
    titleRow.className = "project-item-title-row";

    const nameEl = document.createElement("span");
    nameEl.className = "project-name";
    nameEl.textContent = row.name;
    titleRow.appendChild(nameEl);
    const preset = presetLabel(row.preset);
    if (preset) {
      const kind = document.createElement("span");
      kind.className = "badge";
      kind.textContent = preset;
      titleRow.appendChild(kind);
    }

    if (row.badgeText !== null && row.badgeKind !== null) {
      const badge = document.createElement("span");
      badge.className = `badge badge-${row.badgeKind}`;
      badge.textContent = row.badgeText;
      titleRow.appendChild(badge);
    }

    const pathEl = document.createElement("div");
    pathEl.className = "project-path";
    pathEl.textContent = row.path;
    pathEl.title = row.path;

    selectBtn.append(titleRow, pathEl);
    li.appendChild(selectBtn);

    if (row.canRemove) {
      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "btn btn-remove";
      removeBtn.textContent = "一覧から外す";
      removeBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        callbacks.onRemove(row.path);
      });
      li.appendChild(removeBtn);
    }

    listEl.appendChild(li);
  }
}

export function presetLabel(preset: string | undefined): string {
  switch (preset) {
    case "minimal": return "Minimal";
    case "go-cli": return "Go CLI";
    case "go-library": return "Go Library";
    case "go-wails": return "Go Wails";
    case "kotlin-android": return "Kotlin Android";
    case "python-uv": return "Python uv";
    case "rust-cli": return "Rust CLI";
    case "rust-rune": return "Rust Rune";
    case "rust-tauri": return "Rust Tauri";
    case "ts-web": return "TypeScript Web";
    case "ts-electron": return "TypeScript Electron";
    default: return preset ? Array.from(preset).slice(0, 64).join("") : "";
  }
}
