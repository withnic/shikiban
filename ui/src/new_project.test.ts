import { describe, expect, it } from "vitest";
import type { SetupReport, SetupRequest, SetupResult } from "./api";
import { canPreviewSetup, nextSetupStep, validProjectName } from "./new_project";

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
    const preview = nextSetupStep({ kind: "input" }, { kind: "previewed", report });
    expect(preview).toEqual({ kind: "preview", report });
    const applying = nextSetupStep(preview, { kind: "apply" });
    expect(applying).toEqual({ kind: "applying" });
    expect(nextSetupStep(applying, { kind: "applied", result })).toEqual({ kind: "done" });
    expect(nextSetupStep(applying, {
      kind: "applied",
      result: { ...result, git_error: { code: "git_not_found", message: "Git is missing" } },
    })).toEqual({ kind: "error", message: "Git is missing", retryProject: report.root });
  });
});
