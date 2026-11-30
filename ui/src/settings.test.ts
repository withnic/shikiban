import { expect, it, vi } from "vitest";
import { detectExecutables, onExecutablesDetected, type ConfigResponse, type SettingsInput } from "./api";
import { executableSection, showSettings, validateSettings } from "./settings";

const settings: SettingsInput = {
  general: { reifu_path: "", git_path: "", launcher: "console", workspace_dirs: [], show_details: false },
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
  value = "";
  type = "";
  className = "";
  checked = false;
  disabled = false;
  rows = 0;
  append(...children: TestElement[]) { this.children.push(...children); }
  replaceChildren(...children: TestElement[]) { this.children = children; }
  setAttribute() {}
  add() {}
  showModal() {}
  close() { this.dispatchEvent(new Event("close")); }
  remove() {}
  find(predicate: (el: TestElement) => boolean): TestElement | undefined {
    if (predicate(this)) return this;
    for (const child of this.children) {
      const found = child.find(predicate);
      if (found) return found;
    }
    return undefined;
  }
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

it("checks for updates in settings and opens setup", async () => {
  const body = new TestElement();
  vi.stubGlobal("document", { body, createElement: () => new TestElement() });
  vi.stubGlobal("Option", class { constructor(public text: string, public value: string) {} });
  try {
    vi.mocked(onExecutablesDetected).mockResolvedValue(vi.fn());
    vi.mocked(detectExecutables).mockResolvedValue(undefined);
    const onOpenSetup = vi.fn();
    const response: ConfigResponse = {
      config: {
        version: 1,
        general: { reifu_path: "", git_path: "", launcher: "windows_terminal", workspace_dirs: [], show_details: false },
        tree: { hidden: [".git"] },
        prompts: { phase0: "p0", add_feature: "af", investigate: "investigate" },
        agents: [],
        editors: [],
      },
      config_error: null,
      state_warning: null,
      config_path: "C:\\Users\\me\\AppData\\Roaming\\shikiban\\config.toml",
      default_agent: "claude",
      new_defaults: { parent: "", preset: "", agent: "" },
      run_defaults: { implementer: "claude", reviewer: "codex", no_review: false, notify: true },
      reifu_available: true,
    };
    const checkUpdate = vi.fn<() => Promise<void>>()
      .mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce(undefined);
    showSettings(response, onOpenSetup, checkUpdate);
    const check = body.find((el) => el.textContent === "更新を確かめる")!;
    check.dispatchEvent(new Event("click"));
    expect(check.disabled).toBe(true);
    await vi.waitFor(() => expect(body.find((el) => el.textContent === "確かめられませんでした")).toBeDefined());
    expect(check.disabled).toBe(false);
    check.dispatchEvent(new Event("click"));
    await vi.waitFor(() => expect(body.find((el) => el.textContent === "確認しました")).toBeDefined());
    expect(checkUpdate).toHaveBeenCalledTimes(2);
    expect(body.find((el) => el.textContent === "プロジェクトを並べて置く上のフォルダーです。直下のプロジェクトが一覧に出て、New で作る場所の候補にもなります")).toBeDefined();
    const setupBtn = body.find((el) => el.textContent === "セットアップ")!;
    expect(setupBtn).toBeDefined();
    setupBtn.dispatchEvent(new Event("click"));
    expect(onOpenSetup).toHaveBeenCalledOnce();
  } finally {
    vi.unstubAllGlobals();
  }
});
