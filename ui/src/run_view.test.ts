import { describe, expect, it } from "vitest";
import { agentChoices, formatRunProgress } from "./run_view";

describe("run agent choices", () => {
  const agents = [
    { name: "claude", available: false, is_custom: false, executable: null },
    { name: "codex", available: true, is_custom: false, executable: "codex.exe" },
    { name: "custom", available: true, is_custom: true, executable: "custom.exe" },
  ];

  it("lists unavailable agents without selecting them", () => {
    const choices = agentChoices(agents, "claude");
    expect(choices.options[0]).toEqual({ value: "claude", label: "claude（利用不可）", disabled: true });
    expect(choices.selected).toBe("codex");
    expect(agentChoices(agents, "custom").selected).toBe("custom");
    expect(agentChoices(agents.slice(0, 1), "claude").selected).toBe("");
  });
});

it("formats the active phase, step, agent and elapsed time", () => {
  expect(formatRunProgress({
    phases: [["01", "completed"], ["02", "reviewing"]],
    phase: "02",
    phase_index: 2,
    phase_total: 2,
    step: "review_commit",
    agent: "claude",
    elapsed_ms: 3980,
    last_heartbeat: null,
    logs: [],
    result: null,
    error: null,
  })).toBe("フェーズ 2 / 2 · 02 · review_commit · claude · 3 秒");
});

