import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { commitApply, commitPreview, presetApply, presetRecommendation } from "./api";
import { buildCommitRows, DEFAULT_COMMIT_MESSAGE, showCommitDialog, validCommitMessage } from "./commit_dialog";

vi.mock(import("./api"), async (importOriginal) => ({
  ...await importOriginal(), commitApply: vi.fn(), commitPreview: vi.fn(), presetApply: vi.fn(), presetRecommendation: vi.fn(),
}));

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  checked = false;
  open = false;
  textContent = "";
  type = "";
  value = "";
  rows = 0;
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
      ...(child.tag === tag ? [child] : []), ...child.querySelectorAll(tag),
    ]);
  }
}

let body: Element;
const dialog = () => body.children.at(-1)!;
const settle = async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); };
const buttons = (label: string) => dialog().querySelectorAll("button").filter((node) => node.textContent === label);
function click(label: string) {
  const [button] = buttons(label);
  expect(button?.disabled).toBe(false);
  button?.dispatchEvent(new Event("click"));
}
const entries = [{ status: "??", path: "docs/design/01_project_overview.md", orig_path: null }];
const applied = {
  report: { preset: "ts-electron", previous: "minimal", changed: true, files: [".reifu.jsonc"], skipped: ["prompts/add_feature.md"], synced: true },
  missing_tools: [{ id: "node_js" as const, label: "Node.js" }],
};

beforeEach(() => {
  vi.resetAllMocks();
  body = new Element("body");
  vi.stubGlobal("document", {
    body,
    createElement: (tag: string) => new Element(tag),
    createTextNode: (text: string) => Object.assign(new Element("#text"), { textContent: text }),
  });
  vi.mocked(commitPreview).mockResolvedValue(entries);
  vi.mocked(commitApply).mockResolvedValue(undefined);
});
afterEach(() => vi.unstubAllGlobals());

it("switches to the Phase 0 preset first, reloads the list, and commits on the second press", async () => {
  vi.mocked(presetRecommendation).mockResolvedValueOnce({ current: "minimal", recommended: "ts-electron" }).mockResolvedValue(null);
  vi.mocked(presetApply).mockResolvedValue(applied);
  const committed = vi.fn();
  const hooks = { onPresetChanged: vi.fn(), onOpenSetup: vi.fn() };
  showCommitDialog("demo", committed, hooks);
  await settle();
  expect(dialog().text).toContain("ts-electron — TypeScript の Windows アプリ（Electron）");
  expect(dialog().text).toContain("（今は minimal）");
  expect(dialog().querySelectorAll("input")[0]?.checked).toBe(true);
  click("コミット");
  await settle();
  expect(presetApply).toHaveBeenCalledWith("demo", "ts-electron");
  expect(commitApply).not.toHaveBeenCalled();
  expect(hooks.onPresetChanged).toHaveBeenCalledOnce();
  expect(commitPreview).toHaveBeenCalledTimes(2);
  expect(dialog().text).toContain("もう一度「コミット」を押してください");
  expect(dialog().text).toContain("書き換えなかったファイル: prompts/add_feature.md");
  expect(dialog().text).toContain("このプリセットのランには Node.js が要ります");
  expect(dialog().querySelectorAll("input")).toHaveLength(0);
  expect(buttons("コミット")).toHaveLength(1);
  click("セットアップを開く");
  expect(hooks.onOpenSetup).toHaveBeenCalledOnce();
  click("コミット");
  await settle();
  expect(commitApply).toHaveBeenCalledWith("demo", DEFAULT_COMMIT_MESSAGE);
  expect(committed).toHaveBeenCalledOnce();
});

it("does not commit when the switch fails, and commits without switching when unchecked", async () => {
  vi.mocked(presetRecommendation).mockResolvedValue({ current: "minimal", recommended: "ts-electron" });
  vi.mocked(presetApply).mockRejectedValue(new Error(".reifu.jsonc の検査に通りません"));
  showCommitDialog("demo", vi.fn());
  await settle();
  click("コミット");
  await settle();
  expect(dialog().text).toContain("検査に通りません");
  expect(commitApply).not.toHaveBeenCalled();
  dialog().querySelectorAll("input")[0]!.checked = false;
  click("コミット");
  await settle();
  expect(presetApply).toHaveBeenCalledOnce();
  expect(commitApply).toHaveBeenCalledWith("demo", DEFAULT_COMMIT_MESSAGE);
});

it("shows no switch without a different recommendation or when reifu cannot tell", async () => {
  for (const recommendation of [Promise.resolve(null), Promise.reject(new Error("old reifu"))]) {
    vi.mocked(presetRecommendation).mockReturnValueOnce(recommendation);
    showCommitDialog("demo", vi.fn());
    await settle();
    expect(dialog().text).not.toContain("Phase 0 で決めたプリセット");
    expect(dialog().querySelectorAll("input")).toHaveLength(0);
    expect(buttons("コミット")).toHaveLength(1);
  }
});

it("builds rows for the Git status list and shows both paths of a rename", () => {
  expect(buildCommitRows([])).toEqual([]);
  expect(buildCommitRows([
    { status: "??", path: "docs/設計 メモ.md", orig_path: null },
    { status: "R ", path: "new.md", orig_path: "old.md" },
  ])).toEqual([["??", "docs/設計 メモ.md"], ["R ", "old.md → new.md"]]);
});

it("uses the default message and validates edited messages", () => {
  expect(DEFAULT_COMMIT_MESSAGE).toBe("docs: add design and phases");
  expect(validCommitMessage(DEFAULT_COMMIT_MESSAGE)).toBe(true);
  expect(validCommitMessage("概要\n\n詳細")).toBe(true);
  expect(validCommitMessage("😀".repeat(2000))).toBe(true);
  expect(validCommitMessage("😀".repeat(2001))).toBe(false);
  expect(validCommitMessage("   ")).toBe(false);
  expect(validCommitMessage("text\0")).toBe(false);
});
