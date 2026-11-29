import { afterEach, describe, expect, it, vi } from "vitest";
import {
  activeLimit,
  agentLabel,
  agentLimits,
  describeLimit,
  forgetAgentLimit,
  limitBlocker,
  onAgentLimitsChanged,
  reifuAgentName,
  setAgentLimits,
} from "./limits";

const now = new Date(2026, 10, 29, 21, 16, 0);
const at = (date: Date) => ({ detected_at: "2026-11-29T12:00:00Z", until: date.toISOString(), message: "m" });

afterEach(() => {
  setAgentLimits({});
  vi.useRealTimers();
});

describe("describeLimit", () => {
  it("shows the time left and the reset clock within a day", () => {
    expect(describeLimit(at(new Date(2026, 10, 29, 23, 30)), now)).toBe("上限中・あと 2:14、23:30 に復帰");
    expect(describeLimit(at(new Date(2026, 10, 29, 21, 16, 20)), now)).toBe("上限中・あと 0:01、21:16 に復帰");
  });

  it("shows days and the weekday beyond 24 hours", () => {
    expect(describeLimit(at(new Date(2026, 11, 4, 11, 0)), now)).toBe("上限中・あと 4日 13時間、12/4（金）11:00 に復帰");
  });

  it("says the reset time is unknown without until", () => {
    expect(describeLimit({ detected_at: "", message: "m" }, now)).toBe("上限中・復帰する時刻は不明");
    expect(agentLabel("Codex", { detected_at: "", message: "m" }, now)).toBe("Codex（上限中・復帰する時刻は不明）");
    expect(agentLabel("Codex", null, now)).toBe("Codex");
  });
});

describe("activeLimit", () => {
  it("ends at the reset time and keeps unknown limits", () => {
    const limits = { codex: at(new Date(2026, 10, 29, 23, 30)), claude: { detected_at: "", message: "m" } };
    expect(activeLimit(limits, "codex", now)).not.toBeNull();
    expect(activeLimit(limits, "codex", new Date(2026, 10, 29, 23, 30))).toBeNull();
    expect(activeLimit(limits, "claude", new Date(2030, 0, 1))).not.toBeNull();
    expect(activeLimit(limits, "agy", now)).toBeNull();
  });

  it("explains the blocker with the reset button", () => {
    expect(limitBlocker("Codex", at(new Date(2026, 10, 29, 23, 30)), now)).toBe(
      "Codex は利用の上限中です（あと 2:14、23:30 に復帰）。別のエージェントを選ぶか、復帰を待ってください。課金でリセットしたときは「上限を解除」を押してください。",
    );
  });
});

describe("store", () => {
  it("notifies on change, every minute, and after forgetting a cleared agent", () => {
    vi.useFakeTimers();
    const listener = vi.fn();
    const stop = onAgentLimitsChanged(listener);
    setAgentLimits({ codex: at(new Date(2026, 10, 29, 23, 30)) });
    expect(listener).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(60_000);
    expect(listener).toHaveBeenCalledTimes(2);
    forgetAgentLimit("codex");
    expect(agentLimits()).toEqual({});
    expect(listener).toHaveBeenCalledTimes(3);
    stop();
    vi.advanceTimersByTime(60_000);
    expect(listener).toHaveBeenCalledTimes(3);
  });

  it("maps shikiban agents to reifu names", () => {
    expect(reifuAgentName({ id: "antigravity", command: ["agy"] })).toBe("agy");
    expect(reifuAgentName({ id: "my-agy", command: ["C:\\Tools\\agy.exe"] })).toBe("agy");
    expect(reifuAgentName({ id: "codex", command: ["codex"] })).toBe("codex");
  });
});
