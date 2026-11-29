import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentDef } from "./api";
import { setAgentLimits } from "./limits";
import { applyAgentLimits, resolveDefaultAgentId } from "./project_view";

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

describe("applyAgentLimits", () => {
  afterEach(() => {
    setAgentLimits({});
    vi.unstubAllGlobals();
  });

  it("labels limited agents, disables launch and offers the reset", () => {
    const node = (tag: string) => ({
      tag, textContent: "", className: "", hidden: false, disabled: false, children: [] as unknown[],
      replaceChildren(...children: unknown[]) { this.children = children; },
      addEventListener() { /* Clicks are not exercised here. */ },
      setAttribute() { /* Attributes have no effect in this test. */ },
    });
    vi.stubGlobal("document", { createElement: node });
    const options = [{ value: "claude", textContent: "Claude" }, { value: "antigravity", textContent: "Antigravity" }];
    const select = { value: "antigravity", options };
    const launch = { disabled: false };
    const hint = node("div");
    const root = { querySelector: (id: string) => ({ "#agent-select": select, "#launch-agent-btn": launch, "#agent-limit": hint })[id] ?? null };
    const list: AgentDef[] = [
      agents[0]!,
      { id: "antigravity", name: "Antigravity", command: ["agy"], prompt_args: [], enabled: true },
    ];
    const now = new Date(2026, 10, 29, 21, 16);
    setAgentLimits({ agy: { detected_at: "", until: new Date(2026, 10, 29, 23, 30).toISOString(), message: "m" } });

    applyAgentLimits(root as unknown as ParentNode, list, now);
    expect(options.map((option) => option.textContent)).toEqual(["Claude", "Antigravity（上限中・あと 2:14、23:30 に復帰）"]);
    expect(launch.disabled).toBe(true);
    expect(hint.hidden).toBe(false);
    expect(hint.children.map((child) => (child as { textContent: string }).textContent)).toEqual([
      expect.stringContaining("Antigravity は利用の上限中です") as unknown as string,
      "上限を解除",
    ]);

    select.value = "claude";
    applyAgentLimits(root as unknown as ParentNode, list, now);
    expect(launch.disabled).toBe(false);
    expect(hint.hidden).toBe(true);
  });
});
