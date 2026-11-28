import type { DirEntry, DirListing } from "./api";
import { normalizePathKey } from "./projects";

export interface ProjectTreeState {
  expanded: Set<string>;
  listings: Map<string, DirListing>;
  loading: Set<string>;
  errors: Map<string, string>;
  generation: number;
}

export type TreeStateStore = Map<string, ProjectTreeState>;

export function createTreeState(): ProjectTreeState {
  return {
    expanded: new Set<string>(),
    listings: new Map<string, DirListing>(),
    loading: new Set<string>(),
    errors: new Map<string, string>(),
    generation: 0,
  };
}

export function getOrCreateProjectTreeState(
  store: TreeStateStore,
  projectPath: string,
): ProjectTreeState {
  const key = normalizePathKey(projectPath);
  let state = store.get(key);
  if (state === undefined) {
    state = createTreeState();
    store.set(key, state);
  }
  return state;
}

export function isDirExpanded(state: ProjectTreeState, dirPath: string): boolean {
  return state.expanded.has(normalizePathKey(dirPath));
}

export interface ToggleDirResult {
  expanded: boolean;
  shouldLoad: boolean;
}

/**
 * フォルダーの展開状態をトグルし、初回読み込みが必要かどうかを返す。
 */
export function toggleDirExpanded(
  state: ProjectTreeState,
  dirPath: string,
): ToggleDirResult {
  const key = normalizePathKey(dirPath);
  if (state.expanded.has(key)) {
    state.expanded.delete(key);
    return { expanded: false, shouldLoad: false };
  }
  state.expanded.add(key);
  const shouldLoad = !state.listings.has(key) && !state.loading.has(key);
  return { expanded: true, shouldLoad };
}

export function markDirLoading(state: ProjectTreeState, dirPath: string): void {
  const key = normalizePathKey(dirPath);
  state.loading.add(key);
  state.errors.delete(key);
}

export function applyDirListing(
  state: ProjectTreeState,
  listing: DirListing,
  requestedDir?: string,
): void {
  const key = normalizePathKey(requestedDir ?? listing.dir);
  state.loading.delete(key);
  state.errors.delete(key);
  state.listings.set(key, listing);
}

export function clearDirLoading(state: ProjectTreeState, dirPath: string): void {
  state.loading.delete(normalizePathKey(dirPath));
}

export function markDirError(
  state: ProjectTreeState,
  dirPath: string,
  message: string,
): void {
  const key = normalizePathKey(dirPath);
  state.loading.delete(key);
  state.errors.set(key, message);
}

export function clearProjectTreeListings(state: ProjectTreeState): void {
  state.generation += 1;
  state.listings.clear();
  state.loading.clear();
  state.errors.clear();
}

/**
 * 展開しようとしているディレクトリが祖先（シンボリックリンク・ジャンクションによる循環）と
 * 一致するかを判定する。
 */
export function isCyclicExpansion(
  ancestors: ReadonlySet<string>,
  entryPath: string,
  childListingDir?: string,
): boolean {
  if (ancestors.has(normalizePathKey(entryPath))) {
    return true;
  }
  if (childListingDir !== undefined && ancestors.has(normalizePathKey(childListingDir))) {
    return true;
  }
  return false;
}

export interface TreeCallbacks {
  onToggleDir: (dirPath: string) => void;
  onFolderContextMenu: (dirPath: string, clientX: number, clientY: number) => void;
}

export function renderFileTree(
  container: HTMLElement,
  projectRoot: string,
  state: ProjectTreeState,
  callbacks: TreeCallbacks,
): void {
  container.replaceChildren();

  const rootKey = normalizePathKey(projectRoot);
  const rootError = state.errors.get(rootKey);
  if (rootError !== undefined) {
    const errEl = document.createElement("div");
    errEl.className = "tree-status tree-error";
    errEl.textContent = rootError;
    container.appendChild(errEl);
    return;
  }

  const rootListing = state.listings.get(rootKey);
  if (rootListing === undefined) {
    const loadingEl = document.createElement("div");
    loadingEl.className = "tree-status";
    loadingEl.textContent = state.loading.has(rootKey)
      ? "読み込み中..."
      : "フォルダーを読み込んでいます...";
    container.appendChild(loadingEl);
    return;
  }

  const ul = document.createElement("ul");
  ul.className = "tree-list";
  ul.setAttribute("role", "tree");
  const rootAncestors = new Set<string>([rootKey, normalizePathKey(rootListing.dir)]);
  renderEntries(ul, rootListing, state, 0, rootAncestors, callbacks);
  container.appendChild(ul);
}

function renderEntries(
  listEl: HTMLUListElement,
  listing: DirListing,
  state: ProjectTreeState,
  depth: number,
  ancestors: ReadonlySet<string>,
  callbacks: TreeCallbacks,
): void {
  if (listing.entries.length === 0 && listing.truncated === 0) {
    const emptyLi = document.createElement("li");
    emptyLi.className = "tree-empty";
    emptyLi.style.paddingLeft = `${12 + depth * 16}px`;
    emptyLi.textContent = "（空）";
    listEl.appendChild(emptyLi);
    return;
  }

  for (const entry of listing.entries) {
    listEl.appendChild(renderEntryItem(entry, state, depth, ancestors, callbacks));
  }

  if (listing.truncated > 0) {
    const moreLi = document.createElement("li");
    moreLi.className = "tree-truncated";
    moreLi.style.paddingLeft = `${12 + depth * 16}px`;
    moreLi.textContent = `ほか ${listing.truncated} 件`;
    listEl.appendChild(moreLi);
  }
}

function renderEntryItem(
  entry: DirEntry,
  state: ProjectTreeState,
  depth: number,
  ancestors: ReadonlySet<string>,
  callbacks: TreeCallbacks,
): HTMLLIElement {
  const li = document.createElement("li");
  li.className = "tree-node";
  li.setAttribute("role", "treeitem");

  const row = document.createElement("div");
  row.className = entry.outside_root ? "tree-row tree-row-disabled" : "tree-row";
  row.style.paddingLeft = `${8 + depth * 16}px`;

  if (entry.is_dir) {
    const expanded = !entry.outside_root && isDirExpanded(state, entry.path);
    li.setAttribute("aria-expanded", String(expanded));

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "tree-row-btn";
    btn.disabled = entry.outside_root;
    btn.title = entry.outside_root
      ? "プロジェクト外へのリンクは開けません"
      : entry.path;

    const chevron = document.createElement("span");
    chevron.className = "tree-chevron";
    chevron.textContent = entry.outside_root ? "×" : expanded ? "▾" : "▸";

    const icon = document.createElement("span");
    icon.className = "tree-icon";
    icon.textContent = entry.is_link ? "↗" : "📁";

    const nameEl = document.createElement("span");
    nameEl.className = "tree-name";
    nameEl.textContent = entry.name;

    btn.append(chevron, icon, nameEl);

    if (entry.outside_root) {
      const badge = document.createElement("span");
      badge.className = "badge badge-outside";
      badge.textContent = "プロジェクト外（開けません）";
      btn.appendChild(badge);
    } else if (entry.is_link) {
      const badge = document.createElement("span");
      badge.className = "badge badge-link";
      badge.textContent = "リンク";
      btn.appendChild(badge);
    }

    if (!entry.outside_root) {
      btn.addEventListener("click", () => callbacks.onToggleDir(entry.path));
      row.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        callbacks.onFolderContextMenu(entry.path, ev.clientX, ev.clientY);
      });
    } else {
      row.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
      });
    }

    row.appendChild(btn);
    li.appendChild(row);

    if (expanded) {
      const key = normalizePathKey(entry.path);
      const childUl = document.createElement("ul");
      childUl.className = "tree-list tree-children";
      childUl.setAttribute("role", "group");

      const childErr = state.errors.get(key);
      const childListing = state.listings.get(key);
      if (childErr !== undefined) {
        const errLi = document.createElement("li");
        errLi.className = "tree-status tree-error";
        errLi.style.paddingLeft = `${12 + (depth + 1) * 16}px`;
        errLi.textContent = childErr;
        childUl.appendChild(errLi);
      } else if (childListing === undefined || state.loading.has(key)) {
        const loadingLi = document.createElement("li");
        loadingLi.className = "tree-status";
        loadingLi.style.paddingLeft = `${12 + (depth + 1) * 16}px`;
        loadingLi.textContent = "読み込み中...";
        childUl.appendChild(loadingLi);
      } else if (isCyclicExpansion(ancestors, entry.path, childListing.dir)) {
        const cycleLi = document.createElement("li");
        cycleLi.className = "tree-status";
        cycleLi.style.paddingLeft = `${12 + (depth + 1) * 16}px`;
        cycleLi.textContent = "（循環リンクのため展開できません）";
        childUl.appendChild(cycleLi);
      } else {
        const nextAncestors = new Set(ancestors);
        nextAncestors.add(key);
        nextAncestors.add(normalizePathKey(childListing.dir));
        renderEntries(childUl, childListing, state, depth + 1, nextAncestors, callbacks);
      }

      li.appendChild(childUl);
    }
  } else {
    const fileBox = document.createElement("div");
    fileBox.className = "tree-file";
    fileBox.title = entry.outside_root
      ? "プロジェクト外へのリンクです"
      : entry.path;

    const spacer = document.createElement("span");
    spacer.className = "tree-chevron";
    spacer.textContent = "";

    const icon = document.createElement("span");
    icon.className = "tree-icon";
    icon.textContent = entry.is_link ? "↗" : "📄";

    const nameEl = document.createElement("span");
    nameEl.className = "tree-name";
    nameEl.textContent = entry.name;

    fileBox.append(spacer, icon, nameEl);

    if (entry.outside_root) {
      const badge = document.createElement("span");
      badge.className = "badge badge-outside";
      badge.textContent = "プロジェクト外";
      fileBox.appendChild(badge);
    } else if (entry.is_link) {
      const badge = document.createElement("span");
      badge.className = "badge badge-link";
      badge.textContent = "リンク";
      fileBox.appendChild(badge);
    }

    row.appendChild(fileBox);
    li.appendChild(row);
  }

  return li;
}
