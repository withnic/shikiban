import type { DocCategory, ProjectDocItem, ProjectDocsListing } from "./api";
import { renderMarkdownInto } from "./markdown";

export interface ProjectSpecsState {
  listing: ProjectDocsListing | null;
  loading: boolean;
  error: string | null;
  selectedPath: string | null;
  content: string | null;
  contentLoading: boolean;
  contentError: string | null;
  scrollTop: number;
  listGeneration: number;
  contentGeneration: number;
}

export function createEmptySpecsState(): ProjectSpecsState {
  return {
    listing: null,
    loading: false,
    error: null,
    selectedPath: null,
    content: null,
    contentLoading: false,
    contentError: null,
    scrollTop: 0,
    listGeneration: 0,
    contentGeneration: 0,
  };
}

export interface SpecsViewCallbacks {
  onSelectDoc: (path: string) => void;
  onRefresh: () => void;
}

export function saveSpecsScroll(container: ParentNode, state: ProjectSpecsState): void {
  const pane = container.querySelector<HTMLElement>(".specs-content-pane");
  if (pane !== null) {
    state.scrollTop = pane.scrollTop;
  }
}

export function restoreSpecsScroll(container: ParentNode, state: ProjectSpecsState): void {
  const pane = container.querySelector<HTMLElement>(".specs-content-pane");
  if (pane !== null) {
    pane.scrollTop = state.scrollTop;
  }
}

function renderDocGroup(
  titleText: string,
  docs: readonly ProjectDocItem[],
  selectedPath: string | null,
  onSelectDoc: (path: string) => void,
): HTMLElement {
  const group = document.createElement("div");
  group.className = "specs-group";

  const heading = document.createElement("h4");
  heading.className = "specs-group-title";
  heading.textContent = titleText;
  group.appendChild(heading);

  const list = document.createElement("ul");
  list.className = "specs-list";

  for (const doc of docs) {
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    const isSelected = selectedPath !== null && selectedPath === doc.path;
    btn.className = isSelected ? "specs-item-btn selected" : "specs-item-btn";
    btn.setAttribute("aria-pressed", isSelected ? "true" : "false");
    btn.setAttribute("data-doc-path", doc.path);
    btn.addEventListener("click", () => onSelectDoc(doc.path));

    const row = document.createElement("div");
    row.className = "specs-item-title-row";

    const titleEl = document.createElement("span");
    titleEl.className = "specs-item-title";
    titleEl.textContent = doc.title;
    row.appendChild(titleEl);

    if (doc.total > 0) {
      const badge = document.createElement("span");
      badge.className = "badge specs-check-badge";
      badge.textContent = `済み ${doc.checked}/${doc.total}`;
      row.appendChild(badge);
    }

    const pathEl = document.createElement("div");
    pathEl.className = "specs-item-path";
    pathEl.textContent = doc.path;

    btn.append(row, pathEl);
    li.appendChild(btn);
    list.appendChild(li);
  }

  group.appendChild(list);
  return group;
}

function groupByCategory(docs: readonly ProjectDocItem[], category: DocCategory): ProjectDocItem[] {
  return docs.filter((doc) => doc.category === category);
}

export function renderSpecsPanel(
  container: HTMLElement,
  state: ProjectSpecsState,
  callbacks: SpecsViewCallbacks,
): void {
  const existingPane = container.querySelector<HTMLElement>(".specs-content-pane");
  if (existingPane !== null) {
    state.scrollTop = existingPane.scrollTop;
  }

  container.replaceChildren();

  const layout = document.createElement("div");
  layout.className = "specs-layout";

  // 左ペイン: 文書一覧
  const listPane = document.createElement("aside");
  listPane.className = "specs-list-pane";
  listPane.setAttribute("aria-label", "仕様書と設計書の一覧");

  const listHeader = document.createElement("div");
  listHeader.className = "specs-list-header";

  const listTitle = document.createElement("h3");
  listTitle.className = "specs-list-title";
  listTitle.textContent = "文書";

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "btn";
  refreshBtn.textContent = state.loading ? "更新中..." : "再読み込み";
  refreshBtn.disabled = state.loading;
  refreshBtn.addEventListener("click", () => callbacks.onRefresh());

  listHeader.append(listTitle, refreshBtn);
  listPane.appendChild(listHeader);

  if (state.loading && state.listing === null) {
    const p = document.createElement("p");
    p.className = "specs-empty";
    p.textContent = "文書を読み込んでいます...";
    listPane.appendChild(p);
  } else if (state.error !== null) {
    const p = document.createElement("p");
    p.className = "specs-empty specs-error";
    p.textContent = state.error;
    listPane.appendChild(p);
  } else if (!state.listing || state.listing.docs.length === 0) {
    const p = document.createElement("p");
    p.className = "specs-empty";
    p.textContent = "docs/specs/ や docs/design/ に Markdown 文書がありません。";
    listPane.appendChild(p);
  } else {
    const specs = groupByCategory(state.listing.docs, "specs");
    const designs = groupByCategory(state.listing.docs, "design");
    if (specs.length > 0) {
      listPane.appendChild(renderDocGroup("仕様書", specs, state.selectedPath, callbacks.onSelectDoc));
    }
    if (designs.length > 0) {
      listPane.appendChild(renderDocGroup("設計書", designs, state.selectedPath, callbacks.onSelectDoc));
    }
  }

  // 右ペイン: 本文（スクロール位置を保持する）
  const contentPane = document.createElement("div");
  contentPane.className = "specs-content-pane";
  contentPane.setAttribute("aria-label", "文書の本文");
  contentPane.addEventListener("scroll", () => {
    state.scrollTop = contentPane.scrollTop;
  });

  const selectedDoc =
    state.listing?.docs.find((doc) => doc.path === state.selectedPath) ?? null;

  if (state.selectedPath === null) {
    const empty = document.createElement("p");
    empty.className = "specs-empty";
    empty.textContent = "左の一覧から文書を選択してください。";
    contentPane.appendChild(empty);
  } else {
    const docHeader = document.createElement("header");
    docHeader.className = "specs-content-header";

    const docTitleRow = document.createElement("div");
    docTitleRow.className = "specs-content-title-row";

    const docTitle = document.createElement("h3");
    docTitle.className = "specs-content-title";
    docTitle.textContent = selectedDoc?.title ?? state.selectedPath;
    docTitleRow.appendChild(docTitle);

    if (selectedDoc && selectedDoc.total > 0) {
      const checkBadge = document.createElement("span");
      checkBadge.className = "badge specs-check-badge";
      checkBadge.textContent = `済み ${selectedDoc.checked}/${selectedDoc.total}`;
      docTitleRow.appendChild(checkBadge);
    }

    const docPath = document.createElement("div");
    docPath.className = "specs-content-path";
    docPath.textContent = state.selectedPath;

    docHeader.append(docTitleRow, docPath);
    contentPane.appendChild(docHeader);

    if (state.contentLoading) {
      const p = document.createElement("p");
      p.className = "specs-empty";
      p.textContent = "本文を読み込んでいます...";
      contentPane.appendChild(p);
    } else if (state.contentError !== null) {
      const p = document.createElement("p");
      p.className = "specs-empty specs-error";
      p.textContent = state.contentError;
      contentPane.appendChild(p);
    } else if (state.content !== null) {
      const body = document.createElement("article");
      body.className = "markdown-body";
      renderMarkdownInto(body, state.content);
      contentPane.appendChild(body);
    }
  }

  layout.append(listPane, contentPane);
  container.appendChild(layout);
  contentPane.scrollTop = state.scrollTop;
}
