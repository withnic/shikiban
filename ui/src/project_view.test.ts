import { describe, expect, it } from "vitest";
import type { AgentDef } from "./api";
import { resolveDefaultAgentId } from "./project_view";

const agents: AgentDef[] = [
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

describe("resolveDefaultAgentId", () => {
  it("uses saved default when it matches an enabled agent", () => {
    expect(resolveDefaultAgentId(agents, "gemini")).toBe("gemini");
  });

  it("falls back to first enabled agent when saved default is empty, unknown, or disabled", () => {
    expect(resolveDefaultAgentId(agents, "")).toBe("claude");
    expect(resolveDefaultAgentId(agents, "codex")).toBe("claude");
    expect(resolveDefaultAgentId(agents, "unknown")).toBe("claude");
  });

  it("returns null when no agents are enabled", () => {
    const disabled = agents.map((a) => ({ ...a, enabled: false }));
    expect(resolveDefaultAgentId(disabled, "claude")).toBeNull();
  });
});
