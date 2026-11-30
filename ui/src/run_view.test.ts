import { describe, expect, it } from "vitest";
import type { RunUpdate } from "./api";
import { agentChoices, bindRunPhaseSelection, buildRunFlow, defaultChosenPhase, defaultRunPhaseMode, formatRunProgress, formatStep, limitedAgent, reviewModeAfterImplementerChange, runStartBlocker } from "./run_view";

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

  it("disables limited agents with the time left and keeps a limited preferred agent", () => {
    const now = new Date(2026, 10, 29, 21, 16);
    const limits = { codex: { detected_at: "", until: new Date(2026, 10, 29, 23, 30).toISOString(), message: "m" } };
    const choices = agentChoices(agents, "custom", limits, now);
    expect(choices.options[1]).toEqual({ value: "codex", label: "codex（上限中・あと 2:14、23:30 に復帰）", disabled: true });
    expect(choices.selected).toBe("custom");
    expect(agentChoices(agents, "codex", limits, now).selected).toBe("codex");
    expect(agentChoices(agents, "claude", limits, now).selected).toBe("custom");
    expect(agentChoices(agents, "codex", limits, new Date(2026, 10, 29, 23, 30)).options[1]!.disabled).toBe(false);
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

describe("run flow", () => {
  const progress = (over: Partial<RunUpdate["progress"]> = {}): RunUpdate["progress"] => ({
    phases: [["03_list", "completed"], ["04_alerts", "implementing"], ["05_sync", "pending"]],
    phase: "04_alerts",
    phase_index: 2,
    phase_total: 3,
    step: "implement",
    agent: "claude",
    elapsed_ms: 12000,
    last_heartbeat: null,
    logs: [],
    result: null,
    error: null,
    implementer: "claude",
    reviewer: "codex",
    ...over,
  });
  const states = (flow: ReturnType<typeof buildRunFlow>) => ({
    nodes: flow?.nodes.map((n) => `${n.label}:${n.state}`),
    arrows: flow?.arrows.map((a) => a.note ? `${a.state}:${a.note}` : a.state),
  });

  it("flows from the active step toward the next phase", () => {
    const flow = buildRunFlow(progress(), true);
    expect(states(flow)).toEqual({
      nodes: ["実装:active", "レビュー:todo", "05_sync:todo"],
      arrows: ["flowing", "todo"],
    });
    expect(flow?.title).toBe("フェーズ 2 / 3  04_alerts");
    expect(flow?.nodes.map((n) => n.agent)).toEqual(["claude", "codex", null]);
    expect(flow?.summary).toBe("フェーズ 2 / 3  04_alerts: 実装中（claude）。この後はレビュー");
  });

  it("points the last phase at completion and notes the gate on the arrow", () => {
    const flow = buildRunFlow(progress({
      phases: [["04_alerts", "reviewing"]], phase_index: 1, phase_total: 1,
      step: "review_gate", agent: null, gate_attempt: 2, gate_command: "npm test",
    }), true);
    expect(states(flow)).toEqual({
      nodes: ["実装:done", "レビュー:active", "完了:todo"],
      arrows: ["done", "flowing:検査中（2 回目）"],
    });
    expect(states(buildRunFlow(progress({ step: "implement_gate_fix" }), true)).arrows)
      .toEqual(["flowing:検査の直し", "todo"]);
  });

  it("leaves out the review when the run has none", () => {
    expect(states(buildRunFlow(progress({ no_review: true }), true))).toEqual({
      nodes: ["実装:active", "05_sync:todo"],
      arrows: ["flowing"],
    });
  });

  it("stops the arrows when the run fails, is canceled or finishes", () => {
    expect(states(buildRunFlow(progress({ step: "review", result: "failed" }), false))).toEqual({
      nodes: ["実装:done", "レビュー:failed", "05_sync:todo"],
      arrows: ["done", "stopped"],
    });
    expect(states(buildRunFlow(progress({ result: "canceled" }), false)).nodes)
      .toEqual(["実装:stopped", "レビュー:todo", "05_sync:todo"]);
    expect(states(buildRunFlow(progress({
      phases: [["04_alerts", "completed"]], phase_index: 1, phase_total: 1, step: "review", result: "completed",
    }), false))).toEqual({
      nodes: ["実装:done", "レビュー:done", "完了:done"],
      arrows: ["done", "done"],
    });
  });

  it("has no flow for a plan", () => {
    expect(buildRunFlow(progress({ result: "planned" }), false)).toBeNull();
  });
});

it("labels gate steps with the command and attempt", () => {
  expect(formatStep({ step: "implement_gate", gate_command: "npm run test:e2e", gate_attempt: 1 }))
    .toBe("コミット前の検査（npm run test:e2e・1 回目）");
  expect(formatStep({ step: "review_gate", gate_command: null, gate_attempt: null })).toBe("コミット前の検査");
  expect(formatStep({ step: "review_gate_fix" })).toBe("検査の直し");
  expect(formatStep({ step: "implement" })).toBe("implement");
});


describe("run phase selection", () => {
  const latest = {
    run_id: "last-run",
    started_at: "",
    updated_at: "",
    status: "completed" as const,
    completed: 4,
    total: 4,
  };
  const pending = ["05_x_clipboard"];

  it("defaults to resume after an interrupted, failed or blocked run", () => {
    for (const status of ["implementing", "failed", "blocked"] as const) {
      expect(defaultRunPhaseMode({
        latest_run: { ...latest, status, completed: 3 },
        pending_phases: pending,
      })).toBe("resume");
    }
    // completed でも完了数が総数に届かないランは、段階の表示（中断あり）と同じく再開を選ぶ。
    expect(defaultRunPhaseMode({
      latest_run: { ...latest, completed: 3 },
      pending_phases: pending,
    })).toBe("resume");
  });

  it("defaults to skipping completed phases when new phases exist", () => {
    expect(defaultRunPhaseMode({ latest_run: latest, pending_phases: pending })).toBe("skip_completed");
  });

  it("defaults to neither option on a first run or when a completed run has no known pending phases", () => {
    expect(defaultRunPhaseMode({ latest_run: null, pending_phases: pending })).toBeNull();
    expect(defaultRunPhaseMode({ latest_run: latest, pending_phases: [] })).toBeNull();
    expect(defaultRunPhaseMode({ latest_run: latest })).toBeNull();
    expect(defaultRunPhaseMode({ latest_run: latest, pending_phases: null })).toBeNull();
  });

  it("keeps choosing a phase exclusive with resume and skip-completed", () => {
    const box = () => Object.assign(new EventTarget(), { checked: false });
    const [resume, skipCompleted, chosen] = [box(), box(), box()];
    bindRunPhaseSelection(resume, skipCompleted, "resume", chosen);
    expect([resume.checked, skipCompleted.checked, chosen.checked]).toEqual([true, false, false]);
    chosen.checked = true;
    chosen.dispatchEvent(new Event("change"));
    expect([resume.checked, skipCompleted.checked, chosen.checked]).toEqual([false, false, true]);
    skipCompleted.checked = true;
    skipCompleted.dispatchEvent(new Event("change"));
    expect([resume.checked, skipCompleted.checked, chosen.checked]).toEqual([false, true, false]);
  });

  it("defaults the chosen phase to the first pending one", () => {
    expect(defaultChosenPhase({ phases: ["01", "02", "03"], pending_phases: ["03", "02"] })).toBe("03");
    expect(defaultChosenPhase({ phases: ["01", "02"], pending_phases: null })).toBe("01");
    expect(defaultChosenPhase({ phases: ["01"], pending_phases: ["gone"] })).toBe("01");
    expect(defaultChosenPhase({ phases: [], pending_phases: [] })).toBe("");
  });

  it("unchecks the other option on selection and permits leaving both unchecked", () => {
    const resume = Object.assign(new EventTarget(), { checked: false });
    const skipCompleted = Object.assign(new EventTarget(), { checked: false });
    bindRunPhaseSelection(resume, skipCompleted, "skip_completed");
    expect([resume.checked, skipCompleted.checked]).toEqual([false, true]);

    resume.checked = true;
    resume.dispatchEvent(new Event("change"));
    expect([resume.checked, skipCompleted.checked]).toEqual([true, false]);

    skipCompleted.checked = true;
    skipCompleted.dispatchEvent(new Event("change"));
    expect([resume.checked, skipCompleted.checked]).toEqual([false, true]);

    skipCompleted.checked = false;
    skipCompleted.dispatchEvent(new Event("change"));
    expect([resume.checked, skipCompleted.checked]).toEqual([false, false]);
  });
});

describe("run start blocker", () => {
  const base = { implementer: "claude", mode: "same", reviewer: "codex", allowDirty: false, confirmDirty: false };

  it("explains every reason the start button is disabled", () => {
    expect(runStartBlocker(base)).toBe("");
    expect(runStartBlocker({ ...base, implementer: "" })).toBe("利用可能な実装担当がいません。");
    expect(runStartBlocker({ ...base, mode: "other", reviewer: "" })).toBe("別のレビュー担当を選んでください。");
    expect(runStartBlocker({ ...base, mode: "other", reviewer: "claude" })).toContain("レビュー担当が実装担当と同じです");
    expect(runStartBlocker({ ...base, mode: "other" })).toBe("");
    expect(runStartBlocker({ ...base, allowDirty: true })).toContain("確認してください");
    const now = new Date(2026, 10, 29, 21, 16);
    const limits = { claude: { detected_at: "", message: "m" } };
    expect(runStartBlocker(base, limits, now)).toContain("claude は利用の上限中です（復帰する時刻は不明）");
    const codexFirst = { ...base, implementer: "codex", reviewer: "claude" };
    expect(runStartBlocker({ ...codexFirst, mode: "other" }, limits, now)).toContain("claude は利用の上限中です");
    expect(runStartBlocker({ ...codexFirst, mode: "none" }, limits, now)).toBe("");
    expect(limitedAgent({ implementer: "claude", mode: "none", reviewer: "" }, limits, now)?.agent).toBe("claude");
    expect(runStartBlocker({ ...base, allowDirty: true, confirmDirty: true })).toBe("");
  });

  it("switches to the same reviewer when the implementer becomes the other reviewer", () => {
    // Codex の枠が切れて、実装担当を「別のレビュー担当」だった Claude に替えた場合。
    expect(reviewModeAfterImplementerChange("other", "claude", "claude")).toBe("same");
    expect(reviewModeAfterImplementerChange("other", "agy", "claude")).toBe("other");
    expect(reviewModeAfterImplementerChange("none", "claude", "claude")).toBe("none");
  });
});
