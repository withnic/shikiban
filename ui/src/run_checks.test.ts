import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agentTrustStatus, clearAgentLimit, codexTrustStatus, investigateRun, scanUnpushed, startRun, trustAgents, trustCodex } from "./api";
import { buildProjectRows, presetLabel, renderProjectList } from "./projects";
import { renderProjectView } from "./project_view";
import { agentReportMessage, canInvestigate, checkNewProjectTrust, durationMinutes, longerTimeouts, showInvestigation, showPublishCheck, startWithNetworkCheck, usageLimitMessage } from "./run_checks";
import { agentLimits, setAgentLimits } from "./limits";

vi.mock(import("./api"), async (importOriginal) => ({
  ...await importOriginal(), startRun: vi.fn(), investigateRun: vi.fn(), scanUnpushed: vi.fn(),
  codexTrustStatus: vi.fn(), trustCodex: vi.fn(), clearAgentLimit: vi.fn(),
  agentTrustStatus: vi.fn(), trustAgents: vi.fn(),
}));

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  open = false;
  textContent = "";

  constructor(readonly tag: string) {
    super();
  }

  append(...children: Element[]) { this.children.push(...children); }
  appendChild(child: Element) { this.append(child); return child; }
  replaceChildren(...children: Element[]) { this.children = children; this.textContent = ""; }
  get text(): string { return this.textContent + this.children.map((child) => child.text).join(" "); }
  setAttribute() { /* Attributes have no effect in these tests. */ }
  remove() { this.open = false; }
  showModal() { this.open = true; }
  close() { this.open = false; this.dispatchEvent(new Event("close")); }
  createTHead() { return this.add("thead"); }
  createTBody() { return this.add("tbody"); }
  insertRow() { return this.add("tr"); }
  insertCell() { return this.add("td"); }

  private add(tag: string) {
    const child = new Element(tag);
    this.append(child);
    return child;
  }

  querySelectorAll(tag: string): Element[] {
    return this.children.flatMap((child) => [
      ...(child.tag === tag ? [child] : []), ...child.querySelectorAll(tag),
    ]);
  }
}

const options = {
  implementer: "codex", reviewer: null, no_review: false,
  resume: false, allow_dirty: false, notify: false,
};
const finding = {
  path: "docs/example.md", line: 12, commit: "b1108f0", rule: "email",
  severity: "error", masked: "<email>", value: "synthetic-unmasked-value",
};
const scan = { range: "origin/main..HEAD", commits: 4, findings: [finding] };
let body: Element;
const currentDialog = () => body.children.at(-1)!;
const settle = async () => { await Promise.resolve(); await Promise.resolve(); };
function click(label: string) {
  const button = currentDialog().querySelectorAll("button").find((node) => node.textContent === label);
  expect(button?.disabled).toBe(false);
  button?.dispatchEvent(new Event("click"));
}

beforeEach(() => {
  vi.resetAllMocks();
  body = new Element("body");
  vi.stubGlobal("document", { body, createElement: (tag: string) => new Element(tag) });
});
afterEach(() => vi.unstubAllGlobals());

it.each([
  ["許して始める", "enable"],
  ["このまま始める", "keep_disabled"],
  ["やめる", null],
] as const)("honors %s in the network confirmation", async (label, choice) => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce("confirm_network").mockResolvedValue("started");
  const started = startWithNetworkCheck("demo", options);
  await settle();
  expect(currentDialog().text).toContain("sandbox.network_access: false");
  expect(currentDialog().text).toContain("deny_commands");
  expect(start.mock.calls).toEqual([["demo", options]]);
  click(label);
  expect(await started).toBe(choice !== null);
  expect(start.mock.calls).toEqual(choice === null ? [["demo", options]] : [["demo", options], ["demo", options, choice]]);
});

it("starts without a dialog when the backend allows launch and surfaces enable failures", async () => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce("started");
  expect(await startWithNetworkCheck("demo", options)).toBe(true);
  expect(body.children).toHaveLength(0);
  start.mockResolvedValueOnce("confirm_network").mockRejectedValueOnce(new Error("sync conflict"));
  const pending = startWithNetworkCheck("demo", options);
  await settle();
  click("許して始める");
  await expect(pending).rejects.toThrow("sync conflict");
});

it("asks to trust Codex before a run and registers trust when accepted", async () => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce("confirm_codex_trust").mockResolvedValue("started");
  vi.mocked(trustCodex).mockResolvedValue(undefined);
  const started = startWithNetworkCheck("trust-accept", options);
  await settle();
  expect(currentDialog().text).toContain("まだ信頼していません");
  expect(currentDialog().text).toContain("rules");
  click("信頼する");
  expect(await started).toBe(true);
  expect(trustCodex).toHaveBeenCalledWith("trust-accept");
  expect(start.mock.calls).toEqual([
    ["trust-accept", options],
    ["trust-accept", options, undefined, undefined, true],
  ]);
});

it("starts without trusting when deferred and does not ask again for the same project", async () => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce("confirm_codex_trust").mockResolvedValueOnce("started");
  const first = startWithNetworkCheck("trust-defer", options);
  await settle();
  click("今はしない");
  expect(await first).toBe(true);
  expect(trustCodex).not.toHaveBeenCalled();
  const dialogs = body.children.length;

  start.mockResolvedValueOnce("confirm_codex_trust").mockResolvedValueOnce("started");
  expect(await startWithNetworkCheck("trust-defer", options)).toBe(true);
  expect(body.children).toHaveLength(dialogs);
  expect(trustCodex).not.toHaveBeenCalled();
  expect(start.mock.calls.at(-1)).toEqual(["trust-defer", options, undefined, undefined, true]);
});

it("checks Codex trust after New: asks when unknown, warns when untrusted, and is silent otherwise", async () => {
  const status = vi.mocked(codexTrustStatus);
  const warn = vi.fn();
  status.mockResolvedValueOnce("unknown");
  vi.mocked(trustCodex).mockResolvedValue(undefined);
  vi.mocked(agentTrustStatus).mockResolvedValue(null);
  const pending = checkNewProjectTrust("new-unknown", "codex", warn);
  await settle();
  click("信頼する");
  await pending;
  expect(trustCodex).toHaveBeenCalledWith("new-unknown");

  const dialogs = body.children.length;
  for (const trust of ["untrusted", "trusted", null] as const) {
    status.mockResolvedValueOnce(trust);
    await checkNewProjectTrust(`new-${String(trust)}`, "codex", warn);
  }
  expect(body.children).toHaveLength(dialogs);
  expect(warn.mock.calls).toEqual([["Codex の設定で、このプロジェクトは信頼しないことになっています。rules は効きません"]]);
  expect(trustCodex).toHaveBeenCalledOnce();
});

it("asks every untrusted run agent in one dialog and registers them together", async () => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce({ confirm_trust: { agents: ["claude", "codex"] } }).mockResolvedValue("started");
  vi.mocked(trustAgents).mockResolvedValue({ agents: [] });
  const run = { ...options, implementer: "claude", reviewer: "codex" };
  const started = startWithNetworkCheck("agents-accept", run);
  await settle();
  expect(body.children).toHaveLength(1);
  expect(currentDialog().text).toContain("Claude Code: 許可したコマンド");
  expect(currentDialog().text).toContain("Codex: プロジェクトの Codex の設定");
  expect(currentDialog().text).not.toContain("Gemini CLI");
  click("信頼する");
  expect(await started).toBe(true);
  expect(trustAgents).toHaveBeenCalledWith("agents-accept", ["claude", "codex"]);
  expect(start.mock.calls).toEqual([
    ["agents-accept", run],
    ["agents-accept", run, undefined, undefined, true],
  ]);
});

it("does not start the run and shows the reason when an agent cannot be trusted", async () => {
  vi.mocked(startRun).mockResolvedValueOnce({ confirm_trust: { agents: ["claude", "codex"] } });
  vi.mocked(trustAgents).mockRejectedValueOnce(new Error("信頼を登録できませんでした\nclaude: Claude Code を閉じてからやり直してください"));
  const started = startWithNetworkCheck("agents-fail", options);
  await settle();
  click("信頼する");
  await expect(started).rejects.toThrow("Claude Code を閉じてからやり直してください");
  expect(startRun).toHaveBeenCalledOnce();
});

it("remembers deferred agents per project and asks only new ones", async () => {
  const start = vi.mocked(startRun);
  start.mockResolvedValueOnce({ confirm_trust: { agents: ["claude"] } }).mockResolvedValueOnce("started");
  const first = startWithNetworkCheck("agents-defer", options);
  await settle();
  click("今はしない");
  expect(await first).toBe(true);
  const dialogs = body.children.length;

  start.mockResolvedValueOnce({ confirm_trust: { agents: ["claude"] } }).mockResolvedValueOnce("started");
  expect(await startWithNetworkCheck("agents-defer", options)).toBe(true);
  expect(body.children).toHaveLength(dialogs);

  start.mockResolvedValueOnce({ confirm_trust: { agents: ["claude", "gemini"] } }).mockResolvedValue("started");
  vi.mocked(trustAgents).mockResolvedValue({ agents: [] });
  const third = startWithNetworkCheck("agents-defer", options);
  await settle();
  expect(currentDialog().text).toContain("Gemini CLI");
  expect(currentDialog().text).not.toContain("Claude Code");
  click("信頼する");
  expect(await third).toBe(true);
  expect(trustAgents).toHaveBeenCalledWith("agents-defer", ["gemini"]);
});

it("asks only the Phase 0 agent after New when reifu reports every agent's trust", async () => {
  vi.mocked(agentTrustStatus).mockResolvedValue({ claude: "unknown", codex: "unknown", gemini: "not_required" });
  vi.mocked(trustAgents).mockResolvedValue({ agents: [] });
  const warn = vi.fn();
  const pending = checkNewProjectTrust("new-agents", "claude", warn);
  await settle();
  expect(currentDialog().text).toContain("Claude Code");
  expect(currentDialog().text).not.toContain("Codex");
  click("信頼する");
  await pending;
  expect(trustAgents).toHaveBeenCalledWith("new-agents", ["claude"]);
  expect(codexTrustStatus).not.toHaveBeenCalled();

  const dialogs = body.children.length;
  await checkNewProjectTrust("new-gemini", "gemini", warn);
  vi.mocked(agentTrustStatus).mockResolvedValue({ codex: "untrusted" });
  await checkNewProjectTrust("new-refused", "codex", warn);
  expect(body.children).toHaveLength(dialogs);
  expect(warn.mock.calls).toEqual([["codex の設定で、このプロジェクトは信頼しないことになっています"]]);
  expect(trustAgents).toHaveBeenCalledOnce();
});

it("offers to trust Claude Code and resume when it stopped on an untrusted workspace", async () => {
  const recovery = { run_id: "demo-run", phase: "02_launch", report: "requires approval", trust_agents: ["claude"] };
  vi.mocked(investigateRun).mockResolvedValue({ cause: "agent_trust", recovery, agents: ["claude"] });
  vi.mocked(startRun).mockResolvedValue("started");
  const started = vi.fn();
  showInvestigation("demo", null, vi.fn().mockResolvedValue(undefined), started);
  await settle();
  expect(currentDialog().text).toContain("Claude Code がこのプロジェクトを信頼していない");
  expect(currentDialog().text).toContain("「信頼して続ける」を押すと、表示した報告書を削除します。");
  click("信頼して続ける");
  await settle();
  expect(startRun).toHaveBeenCalledWith("demo", undefined, undefined, recovery);
  expect(started).toHaveBeenCalledOnce();
});

it("offers to trust Codex and resume when the network failure happened without trust", async () => {
  const recovery = { run_id: "demo-run", phase: "02_launch", report: "npm EACCES", trust_codex: true };
  vi.mocked(investigateRun).mockResolvedValue({ cause: "codex_trust", recovery });
  vi.mocked(startRun).mockResolvedValue("started");
  const started = vi.fn();
  showInvestigation("demo", null, vi.fn().mockResolvedValue(undefined), started);
  await settle();
  expect(currentDialog().text).toContain("Codex がこのプロジェクトを信頼していない");
  expect(currentDialog().text).toContain("「信頼して続ける」を押すと、表示した報告書を削除します。");
  click("信頼して続ける");
  await settle();
  expect(startRun).toHaveBeenCalledWith("demo", undefined, undefined, recovery);
  expect(started).toHaveBeenCalledOnce();
});

it("explains a stop that an agent reported", () => {
  expect(agentReportMessage("review_failed")).toContain("レビューからやり直します");
  expect(agentReportMessage("implement_incomplete")).toContain("実装からやり直します");
});

it("explains a usage limit before anything else and clears it after confirmation", async () => {
  const now = new Date(2026, 10, 29, 21, 16);
  const until = new Date(2026, 10, 29, 23, 30).toISOString();
  expect(usageLimitMessage("codex", until, now)).toBe(
    "codex の利用の上限に達しました（あと 2:14、23:30 に復帰）。「再開」で実装担当を変えて続けるか、復帰してから再開してください。課金でリセットしたときは「上限を解除」を押してください。",
  );
  expect(usageLimitMessage("codex", null, now)).toContain("（復帰する時刻は不明）");
  expect(usageLimitMessage("codex", until, new Date(2026, 10, 29, 23, 31))).toContain("復帰する時刻を過ぎたので");

  const later = new Date(Date.now() + 3_600_000).toISOString();
  setAgentLimits({ codex: { detected_at: "", until: later, message: "m" } });
  vi.mocked(investigateRun).mockResolvedValue({ cause: "usage_limit", phase: "02_launch", agent: "codex", until: later });
  vi.mocked(clearAgentLimit).mockResolvedValue(undefined);
  const launch = vi.fn().mockResolvedValue(undefined);
  showInvestigation("demo", null, launch, vi.fn());
  await settle();
  const investigation = currentDialog();
  expect(investigation.text).toContain("codex の利用の上限に達しました");
  expect(launch).not.toHaveBeenCalled();
  click("上限を解除");
  expect(currentDialog().text).toContain("codex の上限を解除します。課金でリセットしたとき");
  expect(clearAgentLimit).not.toHaveBeenCalled();
  click("上限を解除");
  await settle();
  expect(clearAgentLimit).toHaveBeenCalledWith("codex");
  expect(agentLimits()).toEqual({});
  expect(investigation.open).toBe(false);
});

it("resumes a timed out phase with a longer timeout only", async () => {
  expect(canInvestigate(undefined, "timed_out")).toBe(true);
  expect(durationMinutes("30m0s")).toBe(30);
  expect(durationMinutes("1h30m0s")).toBe(90);
  expect(durationMinutes("bogus")).toBeNull();
  expect(longerTimeouts("30m0s")).toEqual([60, 90, 120]);
  expect(longerTimeouts("1h0m0s")).toEqual([90, 120]);
  expect(longerTimeouts("2h0m0s")).toEqual([]);

  const recovery = { run_id: "demo-run", phase: "02_launch", report: null };
  vi.mocked(investigateRun).mockResolvedValue({ cause: "timeout", recovery, timeout: "1h0m0s" });
  vi.mocked(startRun).mockResolvedValue("started");
  const launch = vi.fn().mockResolvedValue(undefined);
  const started = vi.fn();
  showInvestigation("demo", null, launch, started);
  await settle();
  const investigation = currentDialog();
  expect(investigation.text).toContain("1 回の制限時間（1h0m0s）を超えた");
  expect(investigation.querySelectorAll("button").map((button) => button.textContent))
    .not.toContain("60 分に延ばして再開");
  expect(launch).not.toHaveBeenCalled();
  click("2 時間に延ばして再開");
  await settle();
  expect(startRun).toHaveBeenCalledWith("demo", undefined, undefined, { ...recovery, timeout_minutes: 120 });
  expect(started).toHaveBeenCalled();
});

it("explains a gate failure without launching an agent", async () => {
  vi.mocked(investigateRun).mockResolvedValue({ cause: "gate_failed", phase: "02_launch", command: "npm run test:e2e", attempts: 9 });
  const launch = vi.fn().mockResolvedValue(undefined);
  showInvestigation("demo", null, launch, vi.fn());
  await settle();
  expect(currentDialog().text).toContain("コミット前の検査（npm run test:e2e）が、9 回直させても通りませんでした");
  expect(launch).not.toHaveBeenCalled();
});

it("offers investigation for failed and blocked runs and resumes with the displayed report", async () => {
  expect(canInvestigate("blocked", undefined)).toBe(true);
  expect(canInvestigate(undefined, "failed")).toBe(true);
  expect(canInvestigate(undefined, "blocked")).toBe(true);
  expect(canInvestigate("done", "completed")).toBe(false);

  const recovery = { run_id: "demo-run", phase: "02_launch", report: "npm EACCES" };
  vi.mocked(investigateRun).mockResolvedValue({ cause: "network", recovery });
  vi.mocked(startRun).mockResolvedValue("started");
  const launch = vi.fn().mockResolvedValue(undefined);
  const started = vi.fn();
  showInvestigation("demo", null, launch, started);
  await settle();
  expect(currentDialog().text).toContain("ネットワークが許されていない");
  expect(currentDialog().text).toContain(recovery.report);
  expect(launch).not.toHaveBeenCalled();
  click("ネットワークを許して続ける");
  await settle();
  expect(startRun).toHaveBeenCalledWith("demo", undefined, undefined, recovery);
  expect(started).toHaveBeenCalledOnce();
});

it("shows the secret findings and lets the user choose to launch the investigator", async () => {
  const reason = { run_id: "demo-run", phase: "02_launch" };
  vi.mocked(investigateRun).mockResolvedValue({ cause: "secrets", phase: reason.phase, scan });
  const launch = vi.fn().mockResolvedValue(undefined);
  showInvestigation("demo", reason, launch, vi.fn());
  await settle();
  expect(investigateRun).toHaveBeenCalledWith("demo", reason);
  expect(currentDialog().text).toContain("コミットしていません");
  expect(currentDialog().querySelectorAll("td").map((cell) => cell.text)).toEqual([
    "docs/example.md", "12", "b1108f0", "email", "<email>", "error",
  ]);
  expect(currentDialog().text).not.toContain(finding.value);
  expect(launch).not.toHaveBeenCalled();
  click("エージェントに調べさせる");
  expect(launch).toHaveBeenCalledOnce();
});

it("launches the investigator immediately for an unknown cause", async () => {
  vi.mocked(investigateRun).mockResolvedValue({ cause: "unknown", phase: "02_launch", report: null });
  const launch = vi.fn().mockResolvedValue(undefined);
  showInvestigation("demo", null, launch, vi.fn());
  await settle();
  expect(launch).toHaveBeenCalledOnce();
});

it("shows masked publication findings, an empty range summary, and reifu errors", async () => {
  const check = vi.mocked(scanUnpushed);
  check.mockResolvedValueOnce(scan)
    .mockResolvedValueOnce({ ...scan, findings: [] })
    .mockRejectedValueOnce({ code: "reifu_failed", message: "cannot find an upstream or default branch" });

  showPublishCheck("demo");
  await settle();
  expect(check).toHaveBeenCalledWith("demo");
  expect(currentDialog().querySelectorAll("td").map((cell) => cell.text)).toEqual([
    "docs/example.md", "12", "b1108f0", "email", "<email>", "error",
  ]);
  expect(currentDialog().text).not.toContain(finding.value);
  expect(currentDialog().text).toContain("履歴に残ります");
  expect(currentDialog().querySelectorAll("button").map((button) => button.text)).toEqual(["閉じる"]);

  showPublishCheck("demo");
  await settle();
  expect(currentDialog().text).toContain("見つかりませんでした（origin/main..HEAD、4 件のコミット）");

  showPublishCheck("demo");
  await settle();
  expect(currentDialog().text).toContain("cannot find an upstream or default branch");
});

it("maps project presets and truncates unknown ones by character", () => {
  expect([
    "minimal", "go-cli", "go-library", "go-wails", "kotlin-android",
    "python-uv", "rust-cli", "rust-rune", "rust-tauri", "ts-web", "ts-electron",
  ].map(presetLabel)).toEqual([
    "Minimal", "Go CLI", "Go Library", "Go Wails", "Kotlin Android",
    "Python uv", "Rust CLI", "Rust Rune", "Rust Tauri", "TypeScript Web", "TypeScript Electron",
  ]);
  expect(presetLabel("my-custom-preset")).toBe("my-custom-preset");
  expect(presetLabel("😀".repeat(65))).toBe("😀".repeat(64));
  expect(presetLabel(undefined)).toBe("");
});

it("renders the preset in both the project list and selected project header", () => {
  const project = {
    path: "demo", name: "Demo", registered: true, missing: false,
    last_opened_at: null, preset: "ts-electron",
  };
  const list = new Element("ul");
  const view = new Element("div");
  renderProjectList(list as unknown as HTMLElement, buildProjectRows([project], project.path), {
    onSelect: vi.fn(), onRemove: vi.fn(),
  });
  renderProjectView(view as unknown as HTMLElement, { project, config: null, selectedAgentId: null, treeState: null }, {
    onSelectAgent: vi.fn(), onLaunchAgent: vi.fn(), onOpenEditor: vi.fn(), onAddFeature: vi.fn(),
    onToggleDir: vi.fn(), onRefreshTree: vi.fn(), onFolderContextMenu: vi.fn(),
  });
  expect(list.text).toContain("TypeScript Electron");
  expect(view.querySelectorAll("header")[0]?.text).toContain("TypeScript Electron");
});
