import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { investigateRun, scanUnpushed, startRun } from "./api";
import { buildProjectRows, presetLabel, renderProjectList } from "./projects";
import { renderProjectView } from "./project_view";
import { canInvestigate, showInvestigation, showPublishCheck, startWithNetworkCheck } from "./run_checks";

vi.mock(import("./api"), async (importOriginal) => ({
  ...await importOriginal(), startRun: vi.fn(), investigateRun: vi.fn(), scanUnpushed: vi.fn(),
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
  resume: false, skip_completed: false, allow_dirty: false, notify: false,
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
  expect(["minimal", "go-cli", "rust-cli", "ts-web", "ts-electron"].map(presetLabel)).toEqual([
    "Minimal", "Go CLI", "Rust CLI", "TypeScript Web", "TypeScript Electron",
  ]);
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
