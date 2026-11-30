import { afterEach, describe, expect, it, vi } from "vitest";
import { applySetup, checkSetupTarget, listPresets, pickProjectFolder, previewSetup, type SetupReport, type SetupRequest, type SetupResult } from "./api";
import { canPreviewSetup, initialPreset, nextSetupStep, orderedPresets, PHASE0_HINT, PHASE0_PRESET, presetOptionLabel, showSetupDialog, validProjectName } from "./new_project";

const report: SetupReport = {
  root: "C:\\work\\demo", preset: "rust-cli", files: ["AGENTS.md"], changed_paths: [], warnings: [],
};

describe("New and reifu init", () => {
  it("checks Windows names, local folder paths, and the available preset", () => {
    for (const name of ["", ".demo", "-demo", "demo.", "a/b", "COM9.txt", "nul", "a".repeat(65), "demo\n", "日本語"]) {
      expect(validProjectName(name), name).toBe(false);
    }
    expect(validProjectName("Demo_1.2-next")).toBe(true);
    const request: SetupRequest = { kind: "new", parent: "C:\\work", name: "Demo", preset: "rust-cli" };
    const presets = [{ name: "rust-cli", source: "builtin" }];
    expect(canPreviewSetup(request, presets)).toBe(true);
    expect(canPreviewSetup({ ...request, parent: "\\\\server\\share" }, presets)).toBe(false);
    expect(canPreviewSetup({ ...request, name: "LPT1.md" }, presets)).toBe(false);
    expect(canPreviewSetup({ ...request, preset: "unknown" }, presets)).toBe(false);
    expect(canPreviewSetup({ kind: "init", dir: "", preset: request.preset }, presets)).toBe(false);
    expect(canPreviewSetup({ kind: "init", dir: "D:\\work", preset: request.preset }, presets)).toBe(true);
  });

  it("requires preview before applying and keeps the registered project available for Git retry", () => {
    const result: SetupResult = {
      projects: { projects: [], selected: report.root },
      new_defaults: { parent: "C:\\work", preset: report.preset, agent: "codex" },
      report,
      git_error: null,
    };
    expect(nextSetupStep({ kind: "input" }, { kind: "apply" })).toEqual({ kind: "input" });
    const setupPreview = { report, parent_repo: null };
    const preview = nextSetupStep({ kind: "input" }, { kind: "previewed", preview: setupPreview });
    expect(preview).toEqual({ kind: "preview", preview: setupPreview });
    const applying = nextSetupStep(preview, { kind: "apply" });
    expect(applying).toEqual({ kind: "applying" });
    expect(nextSetupStep(applying, { kind: "applied", result })).toEqual({ kind: "done" });
    expect(nextSetupStep(applying, {
      kind: "applied",
      result: { ...result, git_error: { code: "git_not_found", message: "Git is missing" } },
    })).toEqual({ kind: "error", message: "Git is missing", retryProject: report.root });
  });
});

vi.mock("./api", async (importOriginal) => ({
  ...await importOriginal<typeof import("./api")>(),
  applySetup: vi.fn(),
  checkSetupTarget: vi.fn(),
  listPresets: vi.fn(),
  pickProjectFolder: vi.fn(),
  previewSetup: vi.fn(),
}));

// The dialog uses only these DOM operations in the setup workflow.
class TestElement extends EventTarget {
  children: TestElement[] = [];
  textContent = "";
  value = "";
  type = "";
  disabled = false;
  checked = false;
  isConnected = true;
  attributes = new Map<string, string>();

  constructor(readonly tag: string) { super(); }

  append(...children: TestElement[]) { this.children.push(...children); }
  replaceChildren(...children: TestElement[]) { this.children = children; }
  setAttribute(key: string, value: string) { this.attributes.set(key, value); }
  showModal() {}
  close() { this.dispatchEvent(new Event("close")); }
  remove() {}
  click() {
    if (!this.disabled) this.dispatchEvent(new Event("click"));
  }
  find(predicate: (element: TestElement) => boolean): TestElement | undefined {
    if (predicate(this)) return this;
    for (const child of this.children) {
      const found = child.find(predicate);
      if (found) return found;
    }
  }
}

const defaults = { parent: "C:\\work", preset: "rust-cli", agent: "codex" };

async function openInput(dir: string | null, onOpenFirstRunSetup?: () => void, workspaceDirs?: string[], parent = defaults.parent) {
  vi.useFakeTimers();
  const body = new TestElement("body");
  vi.stubGlobal("document", { body, createElement: (tag: string) => new TestElement(tag) });
  vi.stubGlobal("window", globalThis);
  vi.mocked(listPresets).mockResolvedValue([{ name: report.preset, source: "builtin" }]);
  vi.mocked(checkSetupTarget).mockResolvedValue(undefined);
  showSetupDialog({ ...defaults, parent }, dir, vi.fn(), vi.fn(), onOpenFirstRunSetup, workspaceDirs);
  await vi.advanceTimersByTimeAsync(0);

  const find = (tag: string, label?: string) =>
    body.find((element) => element.tag === tag && (label === undefined || element.textContent === label));
  if (dir === null) {
    const name = body.find((element) => element.tag === "label" && element.textContent === "名前")!.children[0]!;
    name.value = "demo";
    name.dispatchEvent(new Event("input"));
  }
  await vi.advanceTimersByTimeAsync(200);
  return { body, find };
}

async function openConfirmation(dir: string | null, onOpenFirstRunSetup?: () => void) {
  const { body, find } = await openInput(dir, onOpenFirstRunSetup);
  find("button", "確認")!.click();
  await vi.advanceTimersByTimeAsync(0);
  return { body, find };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it.each([null, report.root])("requires nested repository consent before submission (%s)", async (dir) => {
  vi.mocked(previewSetup).mockResolvedValue({ report, parent_repo: defaults.parent });
  vi.mocked(applySetup).mockResolvedValue({
    report,
    git_error: null,
    projects: { projects: [], selected: report.root },
    new_defaults: defaults,
  });
  const { body, find } = await openConfirmation(dir);
  const warning = body.find((element) => element.attributes.get("role") === "alert");
  expect(warning?.textContent).toContain(defaults.parent);
  const checkbox = body.find((element) => element.type === "checkbox")!;
  const submit = find("button", dir === null ? "作成" : "導入")!;
  expect(checkbox.checked).toBe(false);
  expect(submit.disabled).toBe(true);
  submit.click();
  expect(applySetup).not.toHaveBeenCalled();

  checkbox.checked = true;
  checkbox.dispatchEvent(new Event("change"));
  expect(submit.disabled).toBe(false);
  submit.click();
  expect(applySetup).toHaveBeenCalledWith(expect.objectContaining(dir === null ? { allow_nested_repo: true, add_workspace: true } : { allow_nested_repo: true }));
  await vi.advanceTimersByTimeAsync(0);
  expect(find("p", "プロジェクトを登録しました。")).toBeDefined();
});

it("refreshes the confirmation when an ancestor becomes a Git repository", async () => {
  const parentRepo = "C:\\work";
  vi.mocked(previewSetup)
    .mockResolvedValueOnce({ report, parent_repo: null })
    .mockResolvedValueOnce({ report, parent_repo: parentRepo });
  vi.mocked(applySetup).mockRejectedValueOnce({ code: "nested_repo_unconfirmed", message: parentRepo });
  const { body, find } = await openConfirmation(report.root);
  expect(body.find((element) => element.type === "checkbox")).toBeUndefined();
  expect(body.find((element) => element.attributes.get("role") === "alert")).toBeUndefined();
  const submit = find("button", "導入")!;
  expect(submit.disabled).toBe(false);
  submit.click();
  await vi.advanceTimersByTimeAsync(0);

  expect(applySetup).toHaveBeenCalledWith(expect.objectContaining({ allow_nested_repo: false }));
  expect(previewSetup).toHaveBeenCalledTimes(2);
  expect(body.find((element) => element.attributes.get("role") === "alert")?.textContent).toContain(parentRepo);
  expect(body.find((element) => element.type === "checkbox")?.checked).toBe(false);
  expect(find("button", "導入")?.disabled).toBe(true);
});

it.each([null, report.root])(
  "warns when preset tools are missing and opens setup without blocking creation (%s)",
  async (dir) => {
    const onOpenSetup = vi.fn();
    vi.mocked(previewSetup).mockResolvedValue({
      report,
      parent_repo: null,
      missing_tools: [{ id: "rust", label: "Rust" }],
    });
    const { body, find } = await openConfirmation(dir, onOpenSetup);
    const warning = body.find((element) => element.textContent.includes("このプリセットのランには Rust が要ります"));
    expect(warning).toBeDefined();
    const openSetupBtn = find("button", "セットアップを開く")!;
    expect(openSetupBtn).toBeDefined();
    openSetupBtn.click();
    expect(onOpenSetup).toHaveBeenCalledOnce();
    // 作成・導入ボタンは止めない（有効のまま）。
    const submit = find("button", dir === null ? "作成" : "導入")!;
    expect(submit.disabled).toBe(false);
  },
);

it("does not show preset tool warning when missing_tools is empty", async () => {
  vi.mocked(previewSetup).mockResolvedValue({
    report,
    parent_repo: null,
    missing_tools: [],
  });
  const { find } = await openConfirmation(null, vi.fn());
  expect(find("button", "セットアップを開く")).toBeUndefined();
});

it.each([
  ["C:\\previous", ["C:\\first", "C:\\second"], "C:\\previous", false],
  ["", ["C:\\first", "C:\\second"], "C:\\first", undefined],
  ["c:/FIRST/", ["C:\\first"], "C:\\first", undefined],
  ["C:\\previous", Array.from({ length: 20 }, (_, i) => "C:\\workspace" + i), "C:\\previous", undefined],
] as const)("selects the previous location before falling back to the first workspace (%s)", async (parent, paths, selected, checked) => {
  const { body, find } = await openInput(null, undefined, [...paths], parent);
  const location = find("select")!;
  expect(location.value).toBe(selected);
  expect(location.children.slice(0, paths.length).map((option) => option.value)).toEqual(paths);
  expect(location.children.at(-1)?.textContent).toBe("ほかのフォルダーを選ぶ…");
  expect(body.find((element) => element.type === "checkbox")?.checked).toBe(checked);
});

it("adds an unlisted location only on apply and shows a workspace save error after creation", async () => {
  vi.mocked(pickProjectFolder).mockResolvedValueOnce(null).mockResolvedValueOnce(defaults.parent);
  vi.mocked(previewSetup).mockResolvedValue({ report, parent_repo: null });
  vi.mocked(applySetup).mockResolvedValue({
    report, git_error: null, workspace_error: { code: "config_invalid", message: "設定が変更されました" },
    projects: { projects: [], selected: report.root }, new_defaults: defaults,
  });
  const { body, find } = await openInput(null, undefined, [], "");
  const pick = async () => {
    const select = find("select")!;
    select.value = select.children.at(-1)!.value;
    select.dispatchEvent(new Event("change"));
    await vi.advanceTimersByTimeAsync(200);
  };
  expect(find("select")!.value).toBe("");
  expect(find("button", "確認")!.disabled).toBe(true);
  expect(body.find((element) => element.type === "checkbox")).toBeUndefined();

  await pick();
  expect(find("select")!.value).toBe("");
  expect(find("button", "確認")!.disabled).toBe(true);
  await pick();
  expect(find("select")!.value).toBe(defaults.parent);
  expect(body.find((element) => element.type === "checkbox")?.checked).toBe(true);
  find("button", "確認")!.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(applySetup).not.toHaveBeenCalled();
  find("button", "作成")!.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(applySetup).toHaveBeenCalledWith(expect.objectContaining({ parent: defaults.parent, add_workspace: true }));
  expect(find("p", "プロジェクトを登録しました。")).toBeDefined();
  expect(body.find((element) => element.attributes.get("role") === "alert")?.textContent)
    .toContain("設定が変更されました");
});

it("puts Phase 0 first, never lists minimal twice, and describes the built-in presets", () => {
  const presets = [
    { name: "rust-cli", source: "builtin" }, { name: "ts-app", source: "user" },
    { name: "minimal", source: "builtin" }, { name: "ts-electron", source: "builtin" },
  ];
  expect(orderedPresets(presets).map(presetOptionLabel)).toEqual([
    "Phase 0 で決める（おすすめ）",
    "rust-cli — Rust のコマンドラインツール",
    "ts-app",
    "ts-electron — TypeScript の Windows アプリ（Electron）",
  ]);
  expect(orderedPresets(presets).filter((preset) => preset.name === "minimal")).toHaveLength(1);
});

it("uses Phase 0 unless the user chose a preset since 011", () => {
  expect(initialPreset({ parent: "", preset: "rust-cli", agent: "" })).toBe(PHASE0_PRESET);
  expect(initialPreset({ parent: "", preset: "", agent: "", preset_chosen: true })).toBe(PHASE0_PRESET);
  expect(initialPreset({ parent: "", preset: "go-cli", agent: "", preset_chosen: true })).toBe("go-cli");
});

it("selects Phase 0 by default, explains it, and creates with minimal", async () => {
  vi.useFakeTimers();
  const body = new TestElement("body");
  vi.stubGlobal("document", { body, createElement: (tag: string) => new TestElement(tag) });
  vi.stubGlobal("window", globalThis);
  vi.mocked(listPresets).mockResolvedValue([{ name: "rust-cli", source: "builtin" }, { name: "minimal", source: "builtin" }]);
  vi.mocked(checkSetupTarget).mockResolvedValue(undefined);
  vi.mocked(previewSetup).mockResolvedValue({ report: { ...report, preset: "minimal" }, parent_repo: null, missing_tools: [] });
  showSetupDialog(defaults, "C:\\work\\demo", vi.fn(), vi.fn());
  await vi.advanceTimersByTimeAsync(0);
  const select = body.find((element) => element.tag === "select")!;
  expect(select.value).toBe("minimal");
  expect(select.children.map((option) => option.textContent)).toEqual(["Phase 0 で決める（おすすめ）", "rust-cli — Rust のコマンドラインツール"]);
  expect(body.find((element) => element.textContent === PHASE0_HINT)).toBeDefined();
  select.value = "rust-cli";
  select.dispatchEvent(new Event("change"));
  expect(body.find((element) => element.textContent === PHASE0_HINT)).toBeUndefined();
  select.value = "minimal";
  select.dispatchEvent(new Event("change"));
  await vi.advanceTimersByTimeAsync(200);
  const confirm = body.find((element) => element.tag === "button" && element.textContent === "確認")!;
  confirm.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(previewSetup).toHaveBeenCalledWith(expect.objectContaining({ preset: "minimal" }));
  expect(body.find((element) => element.textContent.includes("このプリセットのランには"))).toBeUndefined();
});
