import { afterEach, describe, expect, it, vi } from "vitest";
import type { ProjectDocsListing, RunUpdate } from "./api";
import { applyProjectTabVisibility, renderProjectView } from "./project_view";
import { renderProgressSection, buildPhaseProgressModel } from "./progress_view";
import {
  createEmptySpecsState,
  renderSpecsPanel,
  restoreSpecsScroll,
  saveSpecsScroll,
} from "./specs_view";

interface MockEl {
  tag: string;
  id: string;
  className: string;
  textContent: string;
  hidden: boolean;
  disabled: boolean;
  type: string;
  checked: boolean;
  scrollTop: number;
  style: Record<string, string>;
  attrs: Record<string, string>;
  children: MockEl[];
  listeners: Map<string, Array<() => void>>;
  append(...nodes: MockEl[]): void;
  appendChild(node: MockEl): MockEl;
  replaceChildren(...nodes: MockEl[]): void;
  setAttribute(name: string, value: string): void;
  addEventListener(name: string, fn: () => void): void;
  dispatch(name: string): void;
  querySelector<T = MockEl>(selector: string): T | null;
  readonly ownerDocument: Document;
}

function createMockElement(tag: string, ownerDocument: Document): MockEl {
  const el: MockEl = {
    tag: tag.toLowerCase(),
    id: "",
    className: "",
    textContent: "",
    hidden: false,
    disabled: false,
    type: "",
    checked: false,
    scrollTop: 0,
    style: {},
    attrs: {},
    children: [],
    listeners: new Map(),
    ownerDocument,
    append(...nodes: MockEl[]) {
      el.children.push(...nodes);
    },
    appendChild(node: MockEl) {
      el.children.push(node);
      return node;
    },
    replaceChildren(...nodes: MockEl[]) {
      el.children = [...nodes];
    },
    setAttribute(name: string, value: string) {
      el.attrs[name] = value;
      if (name === "id") el.id = value;
    },
    addEventListener(name: string, fn: () => void) {
      const list = el.listeners.get(name) ?? [];
      list.push(fn);
      el.listeners.set(name, list);
    },
    dispatch(name: string) {
      for (const fn of el.listeners.get(name) ?? []) fn();
    },
    querySelector<T = MockEl>(selector: string): T | null {
      const isId = selector.startsWith("#");
      const isClass = selector.startsWith(".");
      const key = selector.slice(1);
      const match = (node: MockEl): MockEl | null => {
        if (isId && node.id === key) return node;
        if (isClass && node.className.split(/\s+/).includes(key)) return node;
        for (const child of node.children) {
          const found = match(child);
          if (found !== null) return found;
        }
        return null;
      };
      return match(el) as T | null;
    },
  };
  return el;
}

function installMockDocument(): Document {
  const doc = {} as Document;
  Object.assign(doc, {
    createElement: (tag: string) => createMockElement(tag, doc),
    createDocumentFragment: () => createMockElement("#fragment", doc),
    createTextNode: (text: string) => {
      const el = createMockElement("#text", doc);
      el.textContent = text;
      return el;
    },
  });
  vi.stubGlobal("document", doc);
  return doc;
}

describe("tabs and specs scroll preservation", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("preserves specs content scrollTop across tab switches and progress updates", () => {
    const doc = installMockDocument();
    const container = createMockElement("main", doc);
    const noop = () => undefined;

    renderProjectView(
      container as unknown as HTMLElement,
      {
        project: {
          path: "C:\\w\\app",
          name: "app",
          registered: true,
          missing: false,
          last_opened_at: null,
        },
        config: null,
        selectedAgentId: null,
        treeState: null,
        activeTab: "progress",
      },
      {
        onSelectAgent: noop,
        onLaunchAgent: noop,
        onOpenEditor: noop,
        onAddFeature: noop,
        onToggleDir: noop,
        onRefreshTree: noop,
        onFolderContextMenu: noop,
        onSelectTab: noop,
      },
    );

    const progressSlot = container.querySelector<MockEl>("#project-progress-slot")!;
    const specsPanel = container.querySelector<MockEl>("#project-tab-specs")!;
    const listing: ProjectDocsListing = {
      project: "C:\\w\\app",
      docs: [
        {
          path: "docs/specs/022_multi_project_dashboard.md",
          category: "specs",
          title: "Dashboard",
          checked: 3,
          total: 8,
        },
      ],
      default_doc: "docs/specs/022_multi_project_dashboard.md",
    };

    const specsState = createEmptySpecsState();
    specsState.listing = listing;
    specsState.selectedPath = listing.default_doc;
    specsState.content = "# Dashboard\n\nLong content";

    renderSpecsPanel(specsPanel as unknown as HTMLElement, specsState, {
      onSelectDoc: noop,
      onRefresh: noop,
    });

    // Switch to specs tab and scroll down.
    applyProjectTabVisibility(container as unknown as ParentNode, "specs");
    const contentPane = specsPanel.querySelector<MockEl>(".specs-content-pane")!;
    expect(specsPanel.hidden).toBe(false);
    contentPane.scrollTop = 420;
    contentPane.dispatch("scroll");
    expect(specsState.scrollTop).toBe(420);

    // Simulate run updates touching the progress slot while on specs tab.
    const runUpdate: RunUpdate = {
      project: "C:\\w\\app",
      running: true,
      progress: {
        phases: [
          ["01_init", "completed"],
          ["02_cache", "implementing"],
        ],
        phase: "02_cache",
        phase_index: 2,
        phase_total: 2,
        step: "implement",
        agent: "codex",
        elapsed_ms: 5_000,
        last_heartbeat: null,
        logs: [],
        result: null,
        error: null,
      },
    };
    renderProgressSection(
      progressSlot as unknown as HTMLElement,
      buildPhaseProgressModel(null, runUpdate, undefined, null),
    );
    expect(specsPanel.querySelector<MockEl>(".specs-content-pane")).toBe(contentPane);
    expect(contentPane.scrollTop).toBe(420);

    // Switch to progress tab, simulate another run update, and switch back to specs.
    saveSpecsScroll(specsPanel as unknown as ParentNode, specsState);
    applyProjectTabVisibility(container as unknown as ParentNode, "progress");
    expect(specsPanel.hidden).toBe(true);
    renderProgressSection(
      progressSlot as unknown as HTMLElement,
      buildPhaseProgressModel(
        null,
        { ...runUpdate, progress: { ...runUpdate.progress, step: "review", agent: "claude" } },
        undefined,
        null,
      ),
    );
    applyProjectTabVisibility(container as unknown as ParentNode, "specs");
    restoreSpecsScroll(specsPanel as unknown as ParentNode, specsState);
    expect(specsPanel.hidden).toBe(false);
    expect(specsPanel.querySelector<MockEl>(".specs-content-pane")).toBe(contentPane);
    expect(contentPane.scrollTop).toBe(420);
  });

  it("hides older completed phases until the fold button is pressed", () => {
    const doc = installMockDocument();
    const slot = createMockElement("div", doc);
    const model = buildPhaseProgressModel(
      {
        project: "C:\\w\\app",
        stage: "ready",
        stage_label: "実装待ち",
        completed: 3,
        total: 4,
        phases: [
          { name: "01", status: "completed", at: "2026-12-01T00:00:00Z" },
          { name: "02", status: "completed", at: "2026-12-03T00:00:00Z" },
          { name: "03", status: "completed", at: "2026-12-02T00:00:00Z" },
          { name: "04", status: "pending" },
        ],
      },
      undefined,
      undefined,
      null,
    );
    const onToggle = vi.fn();
    const rowNames = () =>
      slot.querySelector<MockEl>(".phase-list")!.children.map((li) => li.children[1]!.textContent);

    renderProgressSection(slot as unknown as HTMLElement, model, { expanded: false, onToggle });
    expect(rowNames()).toEqual(["02", "04"]);
    const button = slot.querySelector<MockEl>("#phase-fold-btn")!;
    expect(button.textContent).toBe("▸ 前に完了した 2 件を表示");
    button.dispatch("click");
    expect(onToggle).toHaveBeenCalledTimes(1);

    renderProgressSection(slot as unknown as HTMLElement, model, { expanded: true, onToggle });
    expect(rowNames()).toEqual(["01", "02", "03", "04"]);
  });
});
