import { expect, it } from "vitest";
import type { SettingsInput } from "./api";
import { validateSettings } from "./settings";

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
