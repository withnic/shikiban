import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createFeatureWorktree, type ProjectListItem } from "./api";
import {
  defaultAddFeatureMode,
  isBareRepositoryProject,
  MAX_WORKTREE_NAME_LEN,
  shouldOpenAddFeatureDialog,
  showAddFeatureDialog,
  validateWorktreeName,
} from "./add_feature_dialog";

vi.mock(import("./api"), async (importOriginal) => ({
  ...await importOriginal(),
  createFeatureWorktree: vi.fn(),
}));

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  hidden = false;
  open = false;
  checked = false;
  value = "";
  textContent = "";
  type = "";
  name = "";
  placeholder = "";
  autocomplete = "";
  className = "";

  constructor(readonly tag: string) {
    super();
  }

  append(...children: Element[]) { this.children.push(...children); }
  replaceChildren(...children: Element[]) { this.children = children; this.textContent = ""; }
  get text(): string { return this.textContent + this.children.map((child) => child.text).join(" "); }
  setAttribute() { /* Attributes have no effect in these tests. */ }
  remove() { this.open = false; }
  showModal() { this.open = true; }
  close() { this.open = false; this.dispatchEvent(new Event("close")); }

  querySelectorAll(tag: string): Element[] {
    return this.children.flatMap((child) => [
      ...(child.tag === tag ? [child] : []),
      ...child.querySelectorAll(tag),
    ]);
  }
}

let body: Element;
const dialog = () => body.children.at(-1)!;
const settle = async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); };
const button = (label: string) => dialog().querySelectorAll("button").find((node) => node.textContent === label)!;
const radio = (value: string) => dialog().querySelectorAll("input").find((node) => node.type === "radio" && node.value === value)!;
const textInput = () => dialog().querySelectorAll("input").find((node) => node.type === "text")!;

function makeProject(overrides: Partial<ProjectListItem>): ProjectListItem {
  return {
    path: "C:\\hub\\main",
    name: "hub / main",
    registered: true,
    missing: false,
    last_opened_at: null,
    group_key: "c:\\hub\\.bare",
    group_name: "hub",
    branch: "main",
    is_base: true,
    ...overrides,
  };
}

beforeEach(() => {
  vi.resetAllMocks();
  body = new Element("body");
  vi.stubGlobal("document", {
    body,
    createElement: (tag: string) => new Element(tag),
    createTextNode: (text: string) => Object.assign(new Element("#text"), { textContent: text }),
  });
});

afterEach(() => vi.unstubAllGlobals());

it("validates worktree names against boundaries, charset, and reserved names", () => {
  for (const valid of ["a", "0", "feat-1", "feat_2", "main-2", "console", "com10", "a".repeat(MAX_WORKTREE_NAME_LEN)]) {
    expect(validateWorktreeName(valid), valid).toBeNull();
  }
  for (const invalid of [
    "",
    "a".repeat(MAX_WORKTREE_NAME_LEN + 1),
    "Feature",
    "-feat",
    "_feat",
    "feat.1",
    "feat/1",
    "feat 1",
    "機能",
    "main",
    "master",
    "worktrees",
    "con",
    "prn",
    "aux",
    "nul",
    "com1",
    "com9",
    "lpt1",
    "lpt9",
  ]) {
    expect(validateWorktreeName(invalid), invalid).not.toBeNull();
  }
});

it("opens dialog only for base worktrees or single-member groups", () => {
  const bareMain = makeProject({});
  const bareFeat = makeProject({
    path: "C:\\hub\\worktrees\\feat-1",
    name: "hub / feat-1",
    branch: "feat-1",
    is_base: false,
  });
  const normalSingle = makeProject({
    path: "C:\\repo",
    name: "repo",
    group_key: "c:\\repo\\.git",
    group_name: "repo",
    branch: "feat-only",
    is_base: false,
  });
  const nonGit = makeProject({
    path: "C:\\plain",
    name: "plain",
    group_key: null,
    group_name: null,
    branch: null,
    is_base: false,
  });

  expect(shouldOpenAddFeatureDialog(bareMain, [bareMain, bareFeat])).toBe(true);
  expect(shouldOpenAddFeatureDialog(bareFeat, [bareMain, bareFeat])).toBe(false);
  expect(shouldOpenAddFeatureDialog(normalSingle, [normalSingle])).toBe(true);
  expect(shouldOpenAddFeatureDialog(nonGit, [nonGit])).toBe(false);
});

it("defaults to worktree for bare repos and current folder for normal repos", () => {
  const bareMain = makeProject({});
  const normalMain = makeProject({
    path: "C:\\repo",
    name: "repo",
    group_key: "c:\\repo\\.git",
    group_name: "repo",
  });

  expect(isBareRepositoryProject(bareMain)).toBe(true);
  expect(defaultAddFeatureMode(bareMain)).toBe("worktree");
  expect(isBareRepositoryProject(normalMain)).toBe(false);
  expect(defaultAddFeatureMode(normalMain)).toBe("current");

  showAddFeatureDialog({
    project: bareMain,
    onStartInCurrent: vi.fn(),
    onWorktreeCreated: vi.fn(),
  });
  expect(radio("worktree").checked).toBe(true);
  expect(radio("current").checked).toBe(false);
  expect(button("始める").disabled).toBe(true);
  dialog().close();

  showAddFeatureDialog({
    project: normalMain,
    onStartInCurrent: vi.fn(),
    onWorktreeCreated: vi.fn(),
  });
  expect(radio("worktree").checked).toBe(false);
  expect(radio("current").checked).toBe(true);
  expect(button("始める").disabled).toBe(false);
});

it("prevents double submission, shows progress text, and passes created result", async () => {
  let resolveCreate!: (val: { path: string; branch: string | null; warning: string | null }) => void;
  vi.mocked(createFeatureWorktree).mockReturnValue(
    new Promise((resolve) => { resolveCreate = resolve; }),
  );
  const bareMain = makeProject({});
  const onWorktreeCreated = vi.fn().mockResolvedValue(undefined);
  showAddFeatureDialog({
    project: bareMain,
    onStartInCurrent: vi.fn(),
    onWorktreeCreated,
  });

  const input = textInput();
  input.value = "feat-search";
  input.dispatchEvent(new Event("input"));
  expect(button("始める").disabled).toBe(false);

  button("始める").dispatchEvent(new Event("click"));
  button("始める").dispatchEvent(new Event("click"));
  expect(createFeatureWorktree).toHaveBeenCalledTimes(1);
  expect(createFeatureWorktree).toHaveBeenCalledWith("C:\\hub\\main", "feat-search");
  expect(button("始める").disabled).toBe(true);
  expect(button("キャンセル").disabled).toBe(true);
  expect(dialog().text).toContain("ワークツリーを作っています…");

  const cancelEv = new Event("cancel", { cancelable: true });
  dialog().dispatchEvent(cancelEv);
  expect(cancelEv.defaultPrevented).toBe(true);

  const created = { path: "C:\\hub\\feat-search", branch: "feat-search", warning: null };
  resolveCreate(created);
  await settle();
  expect(dialog().open).toBe(false);
  expect(onWorktreeCreated).toHaveBeenCalledWith(created);
});

it("keeps dialog open and displays IPC error below the input on failure", async () => {
  vi.mocked(createFeatureWorktree).mockRejectedValue({
    code: "project_exists",
    message: "同じ名前のローカルブランチ 'feat-dup' がすでに存在します",
  });
  const onWorktreeCreated = vi.fn();
  showAddFeatureDialog({
    project: makeProject({}),
    onStartInCurrent: vi.fn(),
    onWorktreeCreated,
  });

  const input = textInput();
  input.value = "feat-dup";
  input.dispatchEvent(new Event("input"));
  button("始める").dispatchEvent(new Event("click"));
  await settle();

  expect(onWorktreeCreated).not.toHaveBeenCalled();
  expect(dialog().open).toBe(true);
  expect(dialog().text).toContain("同じ名前のローカルブランチ 'feat-dup' がすでに存在します");
  expect(button("始める").disabled).toBe(false);
  expect(button("キャンセル").disabled).toBe(false);
});

it("starts in current folder without creating a worktree", async () => {
  const onStartInCurrent = vi.fn().mockResolvedValue(undefined);
  const onWorktreeCreated = vi.fn();
  showAddFeatureDialog({
    project: makeProject({
      path: "C:\\repo",
      name: "repo",
      group_key: "c:\\repo\\.git",
      group_name: "repo",
    }),
    onStartInCurrent,
    onWorktreeCreated,
  });

  button("始める").dispatchEvent(new Event("click"));
  await settle();
  expect(createFeatureWorktree).not.toHaveBeenCalled();
  expect(onWorktreeCreated).not.toHaveBeenCalled();
  expect(onStartInCurrent).toHaveBeenCalledTimes(1);
  expect(dialog().open).toBe(false);
});
