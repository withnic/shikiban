import { expect, it, vi } from "vitest";
import { detectExecutables, onExecutablesDetected, type SettingsInput } from "./api";
import { executableSection, validateSettings } from "./settings";

const settings: SettingsInput = {
  general: { reifu_path: "", git_path: "", launcher: "console", workspace_dirs: [] },
  tree: { hidden: [".git"] },
  enabled_agents: ["codex"],
  enabled_editors: ["zed"],
};

it("accepts empty paths and local .exe paths", () => {
  expect(validateSettings(settings)).toBe("");
  const valid = structuredClone(settings);
  valid.general.git_path = "C:\\Program Files\\Git\\git.exe";
  expect(validateSettings(valid)).toBe("");
});

it("rejects unsafe paths, too many workspace folders and control characters", () => {
  const invalid = structuredClone(settings);
  invalid.general.reifu_path = "reifu.exe";
  expect(validateSettings(invalid)).toContain("reifu");
  invalid.general.reifu_path = "";
  invalid.general.workspace_dirs = Array(21).fill("C:\\work");
  expect(validateSettings(invalid)).toContain("20 件");
  invalid.general.workspace_dirs = [];
  invalid.tree.hidden = ["a\tb"];
  expect(validateSettings(invalid)).toContain("制御文字");
});

vi.mock("./api", () => ({
  detectExecutables: vi.fn(),
  onExecutablesDetected: vi.fn(),
}));

class TestElement extends EventTarget {
  children: TestElement[] = [];
  textContent = "";
  disabled = false;
  append(...children: TestElement[]) { this.children.push(...children); }
  replaceChildren(...children: TestElement[]) { this.children = children; }
  setAttribute() {}
}

it("renders executable sources and disables rescanning while a search runs", async () => {
  vi.stubGlobal("document", { createElement: () => new TestElement() });
  try {
    const unlisten = vi.fn();
    vi.mocked(onExecutablesDetected).mockResolvedValue(unlisten);
    vi.mocked(detectExecutables).mockResolvedValueOnce(undefined);
    const dialog = new TestElement();
    const section = executableSection(dialog as unknown as HTMLDialogElement) as unknown as TestElement;
    const [, rows, , button] = section.children;
    await vi.waitFor(() => expect(button?.disabled).toBe(false));

    let finish!: () => void;
    vi.mocked(detectExecutables).mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    button!.dispatchEvent(new Event("click"));
    expect(button!.disabled).toBe(true);
    button!.dispatchEvent(new Event("click"));
    expect(detectExecutables).toHaveBeenCalledTimes(2);

    const publish = vi.mocked(onExecutablesDetected).mock.calls[0]![0];
    publish([
      { kind: "editor", id: "goland", name: "GoLand", status: "found", path: "C:/GoLand.exe", source: "known" },
      { kind: "git", id: "git", name: "Git", status: "found", path: "C:/git.exe", source: "path" },
      { kind: "reifu", id: "reifu", name: "reifu", status: "found", path: "C:/reifu.exe", source: "config" },
      { kind: "agent", id: "codex", name: "Codex", status: "not_found", path: null, source: null },
    ]);
    expect(rows?.children.map((row) => row.textContent)).toEqual([
      "GoLand — C:/GoLand.exe（既知の場所）",
      "Git — C:/git.exe（PATH）",
      "reifu — C:/reifu.exe（設定の絶対パス）",
      "Codex — 見つからない",
    ]);
    finish();
    await vi.waitFor(() => expect(button?.disabled).toBe(false));
    dialog.dispatchEvent(new Event("close"));
    expect(unlisten).toHaveBeenCalledOnce();
  } finally {
    vi.unstubAllGlobals();
  }
});
