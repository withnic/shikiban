import { describe, expect, it } from "vitest";
import type { AgentDef } from "./api";
import { buildFolderContextMenuItems, clampMenuPosition } from "./context_menu";

const sampleAgents: AgentDef[] = [
  {
    id: "claude",
    name: "Claude",
    command: ["claude"],
    prompt_args: ["{prompt}"],
    enabled: true,
  },
  {
    id: "codex",
    name: "Codex",
    command: ["codex"],
    prompt_args: ["{prompt}"],
    enabled: false,
  },
  {
    id: "gemini",
    name: "Gemini",
    command: ["gemini"],
    prompt_args: ["-i", "{prompt}"],
    enabled: true,
  },
];

describe("context_menu", () => {
  it("builds menu items only for enabled agents in order", () => {
    const items = buildFolderContextMenuItems(sampleAgents, "C:\\Projects\\App\\src");
    expect(items).toEqual([
      {
        agentId: "claude",
        agentName: "Claude",
        label: "Claude をここで起動",
        targetDir: "C:\\Projects\\App\\src",
      },
      {
        agentId: "gemini",
        agentName: "Gemini",
        label: "Gemini をここで起動",
        targetDir: "C:\\Projects\\App\\src",
      },
    ]);
  });

  it("returns empty array when no agents are enabled", () => {
    const disabled = sampleAgents.map((a) => ({ ...a, enabled: false }));
    expect(buildFolderContextMenuItems(disabled, "C:\\Projects\\App")).toEqual([]);
  });

  it("clamps menu position within viewport edges", () => {
    // 通常位置（収まる）
    expect(clampMenuPosition(120, 80, 220, 140, 1280, 800)).toEqual({
      left: 120,
      top: 80,
    });

    // 右端・下端からはみ出す場合
    expect(clampMenuPosition(1200, 760, 220, 140, 1280, 800, 8)).toEqual({
      left: 1052,
      top: 652,
    });

    // 左端・上端（負座標）
    expect(clampMenuPosition(-10, 0, 220, 140, 1280, 800, 8)).toEqual({
      left: 8,
      top: 8,
    });
  });
});
