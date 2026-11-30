import indexHtml from "../index.html?raw";
import { renderUpdateNotices, updateBlockReason } from "./updates";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  type SetupCheckReport,
  type SetupLogEvent,
  type SetupStateEvent,
  onSetupLog,
  onSetupState,
  setupCancelInstall,
  setupCancelQueued,
  setupCheck,
  setupGetStatus,
  setupInstallItem,
  setupInstallRequired,
  setupLaunchAgent,
  setupSetGitIdentity,
} from "./api";
import {
  MAX_SETUP_LOG_LINES,
  appendSetupLogLine,
  applyFirstRunReport,
  createFirstRunLifecycleState,
  describeRequiredInstall,
  formatSetupItemStatusLabel,
  getInstallableMissingRequiredItems,
  renderSetupBanner,
  showFirstRunSetupDialog,
  validateGitIdentityInput,
} from "./first_run_setup";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  onSetupLog: vi.fn(),
  onSetupState: vi.fn(),
  setupCancelInstall: vi.fn(),
  setupCancelQueued: vi.fn(),
  setupCheck: vi.fn(),
  setupGetStatus: vi.fn(),
  setupInstallItem: vi.fn(),
  setupInstallRequired: vi.fn(),
  setupLaunchAgent: vi.fn(),
  setupSetGitIdentity: vi.fn(),
}));

class TestElement extends EventTarget {
  children: TestElement[] = [];
  textContent = "";
  value = "";
  type = "";
  id = "";
  className = "";
  disabled = false;
  hidden = false;
  maxLength = 0;
  scrollTop = 0;
  scrollHeight = 100;
  attributes = new Map<string, string>();
  removed = false;

  constructor(readonly tag: string) {
    super();
  }

  append(...children: TestElement[]) {
    this.children.push(...children);
  }

  replaceChildren(...children: TestElement[]) {
    this.children = children;
  }

  setAttribute(key: string, value: string) {
    this.attributes.set(key, value);
  }

  getAttribute(key: string): string | null {
    return this.attributes.get(key) ?? null;
  }

  showModal() {}

  close() {
    this.dispatchEvent(new Event("close"));
  }

  remove() {
    this.removed = true;
  }

  click() {
    if (!this.disabled) {
      this.dispatchEvent(new Event("click"));
    }
  }

  querySelector(selector: string): TestElement | null {
    if (selector.startsWith(".")) return this.find((el) => el.className === selector.slice(1)) ?? null;
    return null;
  }

  find(predicate: (el: TestElement) => boolean): TestElement | undefined {
    if (predicate(this)) return this;
    for (const child of this.children) {
      const found = child.find(predicate);
      if (found) return found;
    }
    return undefined;
  }

  findAll(predicate: (el: TestElement) => boolean, acc: TestElement[] = []): TestElement[] {
    if (predicate(this)) acc.push(this);
    for (const child of this.children) {
      child.findAll(predicate, acc);
    }
    return acc;
  }

  allText(): string {
    return [this.textContent, ...this.children.map((c) => c.allText())]
      .filter((t) => t.length > 0)
      .join("\n");
  }
}

function makeReport(overrides: Partial<SetupCheckReport> = {}): SetupCheckReport {
  return {
    items: [
      {
        id: "git",
        label: "Git",
        requirement: "required",
        status: "ok",
        path: "C:\\Program Files\\Git\\cmd\\git.exe",
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
      {
        id: "git_identity",
        label: "Git の名前・メールアドレス",
        requirement: "required",
        status: "missing",
        path: null,
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
      {
        id: "reifu",
        label: "reifu",
        requirement: "required",
        status: "missing",
        path: null,
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
      {
        id: "agent_claude",
        label: "Claude Code",
        requirement: "required_any_agent",
        status: "ok",
        path: "C:\\Users\\me\\.local\\bin\\claude.exe",
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
      {
        id: "agent_codex",
        label: "Codex",
        requirement: "required_any_agent",
        status: "missing",
        path: null,
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
      {
        id: "agent_antigravity",
        label: "Antigravity",
        requirement: "required_any_agent",
        status: "failed",
        path: null,
        detail: null,
        reason: "導入が失敗しました",
        presets: [],
        enabled: true,
      },
      {
        id: "agent_gemini",
        label: "Gemini",
        requirement: "required_any_agent",
        status: "unavailable",
        path: null,
        detail: null,
        reason: "先に Node.js を入れてください",
        presets: [],
        enabled: true,
      },
      {
        id: "rust",
        label: "Rust",
        requirement: "optional",
        status: "missing",
        path: null,
        detail: "不足: rustup・cargo・MSVC C++ ツール",
        reason: null,
        presets: ["rust-cli"],
        enabled: true,
      },
      {
        id: "go",
        label: "Go",
        requirement: "optional",
        status: "ok",
        path: "C:\\Program Files\\Go\\bin\\go.exe",
        detail: null,
        reason: null,
        presets: ["go-cli"],
        enabled: true,
      },
      {
        id: "node_js",
        label: "Node.js",
        requirement: "optional",
        status: "missing",
        path: null,
        detail: null,
        reason: null,
        presets: ["ts-web", "ts-electron"],
        enabled: true,
      },
      {
        id: "windows_terminal",
        label: "Windows Terminal",
        requirement: "optional",
        status: "ok",
        path: "C:\\Local\\Microsoft\\WindowsApps\\wt.exe",
        detail: null,
        reason: null,
        presets: [],
        enabled: true,
      },
    ],
    has_missing_required: true,
    has_enabled_agent: true,
    winget_available: true,
    npm_available: false,
    git_identity_name: null,
    git_identity_email: null,
    ...overrides,
  };
}

let revision = 0;
function makeState(report = makeReport(), overrides: Partial<SetupStateEvent> = {}): SetupStateEvent {
  return {
    revision: ++revision,
    report,
    installing_item: null,
    queue: [],
    logs: [],
    progress: {},
    cancelling: false,
    finished: false,
    failed: false,
    ...overrides,
  };
}

function action(dialog: TestElement, name: string): TestElement {
  return dialog.find((node) => node.getAttribute("data-action") === name)!;
}

function setupDomStub() {
  const body = new TestElement("body");
  vi.stubGlobal("document", {
    body,
    createElement: (tag: string) => new TestElement(tag),
    getElementById: (id: string) => body.find((el) => el.id === id && !el.removed) ?? null,
  });
  return { body };
}

beforeEach(() => {
  revision = 0;
  vi.mocked(onSetupState).mockResolvedValue(vi.fn());
  vi.mocked(onSetupLog).mockResolvedValue(vi.fn());
  vi.mocked(setupGetStatus).mockResolvedValue(null);
  vi.mocked(setupCheck).mockImplementation(async () => makeState());
});

afterEach(() => {
  (globalThis.document?.getElementById("first-run-setup-dialog") as HTMLDialogElement | null)?.close();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

describe("first-run setup lifecycle and banner (005 §3.1)", () => {
  it("auto-opens once when required items are missing, does not reopen after closing, and shows banner while incomplete", () => {
    const { body } = setupDomStub();
    const banner = new TestElement("div");
    body.append(banner);
    const onOpen = vi.fn();
    const lifecycle = createFirstRunLifecycleState();

    // 起動時に必須が欠けていれば自動で開き、バナーも表示される。
    const missingReport = makeReport({ has_missing_required: true });
    const first = applyFirstRunReport(lifecycle, missingReport);
    expect(first).toEqual({ shouldAutoOpen: true, showBanner: true });
    lifecycle.dialogOpen = true;
    renderSetupBanner(banner as unknown as HTMLElement, missingReport, onOpen);
    expect(banner.hidden).toBe(false);
    expect(banner.allText()).toContain("セットアップが終わっていません");

    // 閉じたあとは再確認が来ても自動で開かない（バナーは出たまま）。
    lifecycle.dialogOpen = false;
    const second = applyFirstRunReport(lifecycle, missingReport);
    expect(second).toEqual({ shouldAutoOpen: false, showBanner: true });
    renderSetupBanner(banner as unknown as HTMLElement, missingReport, onOpen);
    expect(banner.hidden).toBe(false);

    // バナーの「開く」ボタンからいつでも開ける。
    const openBtn = banner.find((el) => el.tag === "button" && el.textContent === "開く")!;
    openBtn.click();
    expect(onOpen).toHaveBeenCalledOnce();

    // 必須がすべて揃ったらバナーは消える。
    const completeReport = makeReport({ has_missing_required: false });
    const third = applyFirstRunReport(lifecycle, completeReport);
    expect(third).toEqual({ shouldAutoOpen: false, showBanner: false });
    renderSetupBanner(banner as unknown as HTMLElement, completeReport, onOpen);
    expect(banner.hidden).toBe(true);
  });

  it("does not auto-open or show banner when all required items are satisfied on startup", () => {
    const { body } = setupDomStub();
    const banner = new TestElement("div");
    body.append(banner);
    const lifecycle = createFirstRunLifecycleState();
    const completeReport = makeReport({ has_missing_required: false });

    expect(applyFirstRunReport(lifecycle, completeReport)).toEqual({
      shouldAutoOpen: false,
      showBanner: false,
    });
    renderSetupBanner(banner as unknown as HTMLElement, completeReport, vi.fn());
    expect(banner.hidden).toBe(true);
    expect(applyFirstRunReport(lifecycle, makeReport({ has_missing_required: true }))).toEqual({
      shouldAutoOpen: false,
      showBanner: true,
    });
  });
});

describe("first-run setup pure helpers", () => {
  it("caps log lines to the most recent 500 entries", () => {
    let lines: string[] = [];
    for (let i = 1; i <= 525; i++) {
      lines = appendSetupLogLine(lines, `line-${i}`);
    }
    expect(lines).toHaveLength(MAX_SETUP_LOG_LINES);
    expect(lines[0]).toBe("line-26");
    expect(lines[lines.length - 1]).toBe("line-525");
  });

  it("validates Git user.name and user.email rules (005 §3.5)", () => {
    expect(validateGitIdentityInput("Alice", "alice@users.noreply.github.com")).toBe("");
    expect(validateGitIdentityInput("  ", "alice@example.com")).toContain("名前");
    expect(validateGitIdentityInput("a".repeat(201), "alice@example.com")).toContain("200");
    expect(validateGitIdentityInput("Alice\nBob", "alice@example.com")).toContain("改行");
    expect(validateGitIdentityInput("Alice", "no-at-sign")).toContain("@");
    expect(validateGitIdentityInput("Alice", "a@b@c")).toContain("@");
    expect(validateGitIdentityInput("Alice", "@domain.com")).toContain("@");
    expect(validateGitIdentityInput("Alice", "user@")).toContain("@");
  });

  it("selects only installable missing required items (excludes git_identity and agents)", () => {
    const report = makeReport();
    expect(getInstallableMissingRequiredItems(report)).toEqual(["reifu"]);
  });

  it("formats status labels accurately", () => {
    const report = makeReport();
    expect(formatSetupItemStatusLabel(report.items[0]!)).toBe("OK");
    expect(formatSetupItemStatusLabel(report.items[1]!)).toBe("未設定");
    expect(formatSetupItemStatusLabel(report.items[2]!)).toBe("未導入");
    expect(formatSetupItemStatusLabel(report.items[5]!)).toBe("失敗");
    expect(formatSetupItemStatusLabel(report.items[6]!)).toBe("利用不可");
  });
});

describe("first-run setup dialog UI (005 §3.2-§3.5, §3.8)", () => {
  it("renders row states, disables Gemini install when npm is missing, and launches found agent", async () => {
    const { body } = setupDomStub();
    const unlistenState = vi.fn();
    const unlistenLog = vi.fn();
    vi.mocked(onSetupState).mockResolvedValue(unlistenState);
    vi.mocked(onSetupLog).mockResolvedValue(unlistenLog);
    vi.mocked(setupLaunchAgent).mockResolvedValue({
      name: "Claude Code",
      cwd: "C:\\Users\\alice",
      mode: "windows_terminal",
    });

    const report = makeReport();
    const dialog = showFirstRunSetupDialog({
      initialState: makeState(report),
    }) as unknown as TestElement;
    await vi.waitFor(() => {
      expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(false);
    });

    const text = body.allText();
    // 管理者権限・ログイン不可・minimal プリセットの説明が表示される。
    expect(text).toContain("管理者の権限");
    expect(text).toContain("ログインしたかどうかは shikiban からは分かりません");
    expect(text).toContain("使うプリセットに応じて");
    expect(text).toContain("minimal");

    // 見つかった行には場所が出る。
    const gitRow = dialog.find((el) => el.getAttribute("data-item-id") === "git")!;
    expect(gitRow.allText()).toContain("C:\\Program Files\\Git\\cmd\\git.exe");
    expect(gitRow.allText()).toContain("OK");

    // 失敗行には理由が出る。
    const agyRow = dialog.find((el) => el.getAttribute("data-item-id") === "agent_antigravity")!;
    expect(agyRow.allText()).toContain("失敗");
    expect(agyRow.allText()).toContain("導入が失敗しました");

    // Gemini の行は npm がないとボタン無効＋理由表示。
    const geminiRow = dialog.find((el) => el.getAttribute("data-item-id") === "agent_gemini")!;
    expect(geminiRow.allText()).toContain("先に Node.js を入れてください");
    expect(geminiRow.allText()).toContain("API キー（GEMINI_API_KEY など）");
    expect(geminiRow.allText()).toContain("Google アカウントでのログインには Antigravity");
    const agentList = dialog.find((el) => el.children.includes(geminiRow))!;
    expect(agentList.children.map((row) => row.getAttribute("data-item-id"))).toEqual([
      "agent_claude", "agent_codex", "agent_antigravity", "agent_gemini",
    ]);
    const geminiInstallBtn = geminiRow.find(
      (el) => el.tag === "button" && el.getAttribute("data-action") === "install",
    )!;
    expect(geminiInstallBtn.disabled).toBe(true);

    // 見つかったエージェントには「ターミナルで起動」ボタンがあり、ID だけを渡して起動する。
    const claudeRow = dialog.find((el) => el.getAttribute("data-item-id") === "agent_claude")!;
    const launchBtn = claudeRow.find(
      (el) => el.tag === "button" && el.textContent === "ターミナルで起動",
    )!;
    expect(launchBtn.disabled).toBe(false);
    launchBtn.click();
    await Promise.resolve();
    expect(setupLaunchAgent).toHaveBeenCalledWith("claude");

    // 閉じるとリスナーが解除される。
    dialog.close();
    expect(unlistenState).toHaveBeenCalledOnce();
    expect(unlistenLog).toHaveBeenCalledOnce();
  });

  it("keeps other actions available, shows queued rows, and caps logs during installation", async () => {
    setupDomStub();
    let emitState!: (event: SetupStateEvent) => void;
    let emitLog!: (event: SetupLogEvent) => void;
    vi.mocked(onSetupState).mockImplementation(async (cb) => {
      emitState = cb;
      return () => {};
    });
    vi.mocked(onSetupLog).mockImplementation(async (cb) => {
      emitLog = cb;
      return () => {};
    });
    vi.mocked(setupCancelInstall).mockResolvedValue(true);
    vi.mocked(setupCancelQueued).mockResolvedValue(true);
    const dialog = showFirstRunSetupDialog({ initialState: makeState() }) as unknown as TestElement;
    await vi.waitFor(() => expect(action(dialog, "recheck").disabled).toBe(false));

    const row = (id: string) => dialog.find((el) => el.getAttribute("data-item-id") === id)!;
    action(row("agent_antigravity"), "install").click();
    expect(setupInstallItem).toHaveBeenCalledWith("agent_antigravity");
    const installing = makeReport();
    installing.items.find((item) => item.id === "agent_antigravity")!.status = "installing";
    installing.items.find((item) => item.id === "agent_codex")!.status = "queued";
    const running = makeState(installing, { installing_item: "agent_antigravity", queue: ["agent_codex"] });
    emitState(running);

    expect(action(row("agent_antigravity"), "install")).toBeUndefined();
    expect(action(row("rust"), "install").disabled).toBe(false);
    expect(action(row("agent_gemini"), "install").disabled).toBe(true);
    expect(action(dialog, "install-required").disabled).toBe(false);
    expect(action(dialog, "recheck").disabled).toBe(false);
    expect(action(dialog, "close").disabled).toBe(false);
    expect(action(dialog, "set-git-identity").disabled).toBe(false);
    expect(action(dialog, "cancel").disabled).toBe(false);
    expect(row("agent_codex").allText()).toContain("待機中");
    expect(action(row("agent_codex"), "install")).toBeUndefined();
    action(row("agent_codex"), "cancel-queued").click();
    expect(setupCancelQueued).toHaveBeenCalledWith("agent_codex");
    action(dialog, "install-required").click();
    expect(setupInstallRequired).toHaveBeenCalledOnce();

    for (let i = 1; i <= 520; i++) {
      emitLog({ revision: ++revision, item: "agent_antigravity", line: `log-line-${i}` });
    }
    const renderedLines = dialog.find((el) => el.className === "setup-log")!.textContent.split("\n");
    expect(renderedLines).toHaveLength(500);
    expect(renderedLines[0]).toBe("log-line-21");
    expect(renderedLines[499]).toBe("log-line-520");

    action(dialog, "cancel").click();
    expect(setupCancelInstall).toHaveBeenCalledOnce();
    const cancelled = makeReport();
    const agy = cancelled.items.find((item) => item.id === "agent_antigravity")!;
    agy.status = "missing";
    agy.reason = "中止しました。winget が起動したインストーラーは裏で続いていることがあります。少し待ってから『再確認』してください";
    emitState(makeState(cancelled, { finished: true }));
    expect(row("agent_antigravity").allText()).toContain(agy.reason);
    expect(action(dialog, "cancel")).toBeUndefined();
    expect(action(dialog, "recheck").disabled).toBe(false);
    expect(action(dialog, "close").disabled).toBe(false);

    vi.mocked(setupCheck).mockImplementation(async () => makeState(cancelled));
    action(dialog, "recheck").click();
    await vi.waitFor(() => expect(action(dialog, "recheck").disabled).toBe(false));
    expect(row("agent_antigravity").allText()).toContain(agy.reason);
    const found = structuredClone(cancelled);
    const foundRow = found.items.find((item) => item.id === "agent_antigravity")!;
    foundRow.status = "ok";
    foundRow.reason = null;
    vi.mocked(setupCheck).mockImplementation(async () => makeState(found));
    action(dialog, "recheck").click();
    await vi.waitFor(() => expect(dialog.allText()).toContain("Antigravity が見つかりました"));
    expect(row("agent_antigravity").allText()).not.toContain(agy.reason);
  });

  it("submits Git identity form and hides inputs once configured (005 §3.5)", async () => {
    setupDomStub();
    vi.mocked(onSetupState).mockResolvedValue(vi.fn());
    vi.mocked(onSetupLog).mockResolvedValue(vi.fn());
    const configuredReport = makeReport({
      git_identity_name: "Alice",
      git_identity_email: "alice@users.noreply.github.com",
    });
    const identityItem = configuredReport.items.find((i) => i.id === "git_identity")!;
    identityItem.status = "ok";
    identityItem.detail = "Alice <alice@users.noreply.github.com>";
    vi.mocked(setupSetGitIdentity).mockImplementation(async () => makeState(configuredReport));

    const dialog = showFirstRunSetupDialog({
      initialState: makeState(),
    }) as unknown as TestElement;
    await vi.waitFor(() => {
      expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(false);
    });

    expect(dialog.allText()).toContain("メールアドレスと名前はコミットに記録され、push すると公開されます");
    const nameInput = dialog.find((el) => el.getAttribute("data-field") === "git-name")!;
    const emailInput = dialog.find((el) => el.getAttribute("data-field") === "git-email")!;
    expect(nameInput.value).toBe("");
    expect(emailInput.value).toBe("you@example.com");
    nameInput.value = "Alice";
    nameInput.dispatchEvent(new Event("input"));
    emailInput.value = "alice@users.noreply.github.com";
    emailInput.dispatchEvent(new Event("input"));

    const saveBtn = dialog.find((el) => el.getAttribute("data-action") === "set-git-identity")!;
    saveBtn.click();
    await Promise.resolve();
    await Promise.resolve();

    expect(setupSetGitIdentity).toHaveBeenCalledWith("Alice", "alice@users.noreply.github.com");
    // 設定済みになったら値を出し、入力欄は出さない。
    expect(dialog.allText()).toContain("Alice <alice@users.noreply.github.com>");
    expect(dialog.find((el) => el.getAttribute("data-field") === "git-name")).toBeUndefined();
    expect(dialog.find((el) => el.getAttribute("data-field") === "git-email")).toBeUndefined();
  });

  it("refreshes a cached report on open and removes an ineligible Gemini row from the DOM", async () => {
    setupDomStub();
    vi.mocked(onSetupState).mockResolvedValue(vi.fn());
    vi.mocked(onSetupLog).mockResolvedValue(vi.fn());
    const report = makeReport();
    vi.mocked(setupCheck).mockImplementation(async () => makeState({
      ...report,
      items: report.items.filter((item) => item.id !== "agent_gemini"),
    }));
    const dialog = showFirstRunSetupDialog({
      initialState: makeState(report),
    }) as unknown as TestElement;
    const geminiRow = () => dialog.find((el) => el.getAttribute("data-item-id") === "agent_gemini");
    expect(geminiRow()).toBeDefined();
    await vi.waitFor(() => expect(geminiRow()).toBeUndefined());
    expect(setupCheck).toHaveBeenCalledOnce();
    expect(dialog.allText()).not.toContain("GEMINI_API_KEY");
  });

  it("falls back to setupGetStatus / setupCheck when opened without initial state", async () => {
    setupDomStub();
    vi.mocked(onSetupState).mockResolvedValue(vi.fn());
    vi.mocked(onSetupLog).mockResolvedValue(vi.fn());
    vi.mocked(setupGetStatus).mockResolvedValue(null);
    vi.mocked(setupCheck).mockImplementation(async () => makeState());
    vi.mocked(setupInstallRequired).mockResolvedValue(undefined);

    const dialog = showFirstRunSetupDialog() as unknown as TestElement;
    await vi.waitFor(() => expect(setupCheck).toHaveBeenCalledOnce());

    const batchBtn = dialog.find((el) => el.getAttribute("data-action") === "install-required")!;
    expect(batchBtn.disabled).toBe(false);
    batchBtn.click();
    await Promise.resolve();
    expect(setupInstallRequired).toHaveBeenCalledOnce();
  });
  it("ticks elapsed time without output and restores the active queue and logs from the banner", async () => {
    vi.useFakeTimers();
    const { body } = setupDomStub();
    let now = 100_000;
    const report = makeReport();
    report.items.find((item) => item.id === "agent_antigravity")!.status = "installing";
    report.items.find((item) => item.id === "agent_codex")!.status = "queued";
    const running = makeState(report, {
      installing_item: "agent_antigravity",
      queue: ["agent_codex"],
      progress: { agent_antigravity: { started_at_ms: now, last_line: null } },
    });
    const first = showFirstRunSetupDialog({ initialState: running, now: () => now }) as unknown as TestElement;
    const elapsed = () => first.find((el) => el.className === "setup-elapsed")!.textContent;
    expect(elapsed()).toBe("0:00");
    expect(first.find((el) => el.className === "setup-last-line")!.hidden).toBe(true);
    now += 1000;
    await vi.advanceTimersByTimeAsync(1000);
    expect(elapsed()).toBe("0:01");
    expect(first.allText()).toContain("パッケージの一覧の更新で数分かかることがあります");
    action(first, "close").click();
    expect(first.removed).toBe(true);

    const reopenedSnapshot = makeState(report, {
      ...running,
      revision: ++revision,
      progress: { agent_antigravity: { started_at_ms: 100_000, last_line: "Downloading…" } },
      logs: [{ revision, item: "agent_antigravity", line: "Downloading…" }],
    });
    vi.mocked(setupGetStatus).mockResolvedValue(reopenedSnapshot);
    const banner = new TestElement("div");
    body.append(banner);
    const onOpen = () => showFirstRunSetupDialog({ initialState: running, now: () => now });
    renderSetupBanner(banner as unknown as HTMLElement, report, onOpen, running);
    expect(banner.allText()).toContain("Antigravity を導入中（あと 1 件）");
    banner.children[0]!.click();
    await vi.advanceTimersByTimeAsync(0);
    const reopened = body.find((el) => el.id === "first-run-setup-dialog" && !el.removed)!;
    expect(reopened.allText()).toContain("待機中");
    expect(reopened.find((el) => el.className === "setup-last-line")!.textContent).toBe("Downloading…");
    const logSection = reopened.children.findIndex((el) => el.className === "setup-log-section");
    expect(logSection).toBeGreaterThanOrEqual(0);
    expect(logSection).toBeLessThan(reopened.children.findIndex((el) => el.className === "setup-items"));
    expect(reopened.children[logSection]!.hidden).toBe(false);
    expect(reopened.children[logSection]!.allText()).toContain("Downloading…");
    expect(setupGetStatus).toHaveBeenCalledTimes(2);
    reopened.close();
    const completed = makeState(report, { finished: true, failed: true });
    renderSetupBanner(banner as unknown as HTMLElement, report, onOpen, completed);
    expect(banner.allText()).toContain("セットアップの導入が終わりました。失敗した項目があります");
  });

  it("explains required-install targets and why the button is disabled", () => {
    const report = makeReport();
    expect(describeRequiredInstall(report)).toEqual(["reifu を入れます"]);
    report.items.find((item) => item.id === "git")!.status = "missing";
    expect(describeRequiredInstall(report)).toEqual(["Git・reifu を入れます"]);
    report.items.find((item) => item.id === "git")!.status = "ok";
    report.items.find((item) => item.id === "reifu")!.status = "ok";
    report.has_enabled_agent = false;
    expect(describeRequiredInstall(report)).toEqual([
      "エージェントは、下の『AI エージェント』の行から選んで入れてください",
      "Git の名前とメールアドレスは、入力欄から保存してください",
    ]);
    report.items.find((item) => item.id === "git_identity")!.status = "ok";
    report.has_enabled_agent = true;
    report.has_missing_required = false;
    expect(describeRequiredInstall(report)).toEqual(["必須の項目はそろっています"]);
  });

  it("reports the recheck time and changes without replacing active or queued rows", async () => {
    setupDomStub();
    const report = makeReport();
    report.items.find((item) => item.id === "reifu")!.status = "installing";
    report.items.find((item) => item.id === "agent_codex")!.status = "queued";
    const running = { installing_item: "reifu", queue: ["agent_codex"] } as const;
    const active = { ...running, queue: [...running.queue] };
    const dialog = showFirstRunSetupDialog({
      initialState: makeState(report, active),
      now: () => new Date(2026, 10, 29, 14, 5).getTime(),
    }) as unknown as TestElement;
    await vi.waitFor(() => expect(action(dialog, "recheck").disabled).toBe(false));
    const checked = structuredClone(report);
    checked.items.find((item) => item.id === "agent_antigravity")!.status = "ok";
    const notice = "前の導入が裏で続いています（vs_installer.exe）。終わってから『再確認』してください";
    checked.background_installer_notice = notice;
    vi.mocked(setupCheck).mockImplementation(async () => makeState(checked, active));
    action(dialog, "recheck").click();
    expect(action(dialog, "recheck").textContent).toBe("確認中…");
    await vi.waitFor(() => expect(dialog.allText()).toContain("確認しました（14:05） Antigravity が見つかりました"));
    expect(dialog.allText().indexOf(notice)).toBeGreaterThan(dialog.allText().indexOf("確認しました（14:05）"));
    checked.background_installer_notice = null;
    expect(dialog.find((el) => el.getAttribute("data-item-id") === "reifu")!.allText()).toContain("導入中…");
    expect(dialog.find((el) => el.getAttribute("data-item-id") === "agent_codex")!.allText()).toContain("待機中");
    action(dialog, "recheck").click();
    await vi.waitFor(() => expect(dialog.allText()).toContain("確認しました（14:05） 変わった項目はありません"));
    expect(dialog.allText()).not.toContain(notice);
  });

  it("edits global Git identity while installing and skips cancelled or unchanged edits", async () => {
    setupDomStub();
    const configured = (name: string, email: string) => {
      const report = makeReport({ git_identity_name: name, git_identity_email: email });
      const row = report.items.find((item) => item.id === "git_identity")!;
      row.status = "ok";
      row.detail = `${name} <${email}>`;
      report.items.find((item) => item.id === "reifu")!.status = "installing";
      return report;
    };
    const active = { installing_item: "reifu" } as const;
    const dialog = showFirstRunSetupDialog({ initialState: makeState(configured("Alice", "alice@example.com"), active) }) as unknown as TestElement;
    await vi.waitFor(() => expect(action(dialog, "recheck").disabled).toBe(false));
    const field = (name: string) => dialog.find((el) => el.getAttribute("data-field") === name)!;
    function type(name: string, value: string) {
      field(name).value = value;
      field(name).dispatchEvent(new Event("input"));
    }

    action(dialog, "edit-git-identity").click();
    expect(field("git-name").value).toBe("Alice");
    expect(field("git-email").value).toBe("alice@example.com");
    expect(dialog.allText()).toContain("メールアドレスと名前はコミットに記録され、push すると公開されます");
    expect(dialog.allText()).toContain("これから作るコミットに使われます。今までのコミットは変わりません");
    type("git-name", "Discard");
    action(dialog, "cancel-git-edit").click();
    expect(dialog.allText()).toContain("Alice <alice@example.com>");
    expect(field("git-name")).toBeUndefined();

    action(dialog, "edit-git-identity").click();
    action(dialog, "set-git-identity").click();
    expect(setupSetGitIdentity).not.toHaveBeenCalled();
    expect(field("git-name")).toBeUndefined();

    vi.mocked(setupSetGitIdentity).mockImplementation(async () => makeState(configured("Bob", "bob@example.com"), active));
    action(dialog, "edit-git-identity").click();
    type("git-name", "Bob");
    type("git-email", "bob@example.com");
    action(dialog, "set-git-identity").click();
    await vi.waitFor(() => expect(dialog.allText()).toContain("Bob <bob@example.com>"));
    expect(setupSetGitIdentity).toHaveBeenCalledExactlyOnceWith("Bob", "bob@example.com");
    expect(field("git-name")).toBeUndefined();
  });
});

describe("update notices", () => {
  const required = { current: "0.8.9", version: "0.9.0", required: true };
  const reifu = { current: "0.9.0", version: "0.9.1", required: false };
  const shikiban = { current: "0.1.3", version: "0.1.4" };

  it("keeps setup before required or optional reifu and shikiban, with actions for each version", () => {
    const { body } = setupDomStub();
    const setup = new TestElement("div");
    const updates = new TestElement("div");
    body.append(setup, updates);
    renderSetupBanner(setup as unknown as HTMLElement, makeReport({ has_missing_required: true }), vi.fn());
    const apply = vi.fn();
    const skip = vi.fn();
    const host = updates as unknown as HTMLElement;
    renderUpdateNotices(host, { reifu: required, shikiban }, () => "", apply, skip);
    expect(indexHtml).toMatch(/id="setup-incomplete-banner"[\s\S]+id="update-notices"/);
    expect(setup.hidden).toBe(false);
    expect(updates.children[0]!.children.map((node) => node.textContent)).toEqual([
      "reifu の更新が必要（今 v0.8.9、v0.9.0 以上が必要）", "更新する",
    ]);
    expect(updates.children[1]!.children.map((node) => node.textContent)).toEqual([
      "shikiban の新しい版 v0.1.4 があります（今 v0.1.3）", "更新して再起動", "今回は見送る",
    ]);
    updates.children[0]!.children[1]!.click();
    updates.children[1]!.children[1]!.click();
    updates.children[1]!.children[2]!.click();
    expect(apply.mock.calls).toEqual([["reifu", "0.9.0"], ["shikiban", "0.1.4"]]);
    expect(skip.mock.calls).toEqual([["shikiban", "0.1.4"]]);
    renderUpdateNotices(host, { reifu, shikiban }, () => "", apply, skip);
    expect(updates.children[0]!.children[0]!.textContent).toBe("reifu の新しい版 v0.9.1 があります（今 v0.9.0）");
    updates.children[0]!.children[2]!.click();
    expect(skip).toHaveBeenLastCalledWith("reifu", "0.9.1");
    renderUpdateNotices(host, { reifu: null, shikiban: null }, () => "", apply, skip);
    expect(updates.children).toEqual([]);
  });

  it.each([
    [true, false, "ランが終わってから更新できます"],
    [false, true, "導入が終わってから更新できます"],
  ])("disables both update buttons while work is active", (running, installing, text) => {
    setupDomStub();
    const container = new TestElement("div");
    renderUpdateNotices(container as unknown as HTMLElement, { reifu, shikiban },
      (product) => updateBlockReason(running, installing, null, product), vi.fn(), vi.fn());
    for (const notice of container.children) {
      expect(notice.children[1]!.disabled).toBe(true);
      expect(notice.children.at(-1)!.textContent).toBe(text);
    }
  });

  it("says 更新中 only on the product being updated", () => {
    setupDomStub();
    const container = new TestElement("div");
    renderUpdateNotices(container as unknown as HTMLElement, { reifu, shikiban },
      (product) => updateBlockReason(false, false, "reifu", product), vi.fn(), vi.fn());
    const [reifuNotice, shikibanNotice] = container.children;
    expect(reifuNotice!.children[1]!.disabled).toBe(true);
    expect(reifuNotice!.children.at(-1)!.textContent).toBe("更新中…");
    expect(shikibanNotice!.children[1]!.disabled).toBe(true);
    expect(shikibanNotice!.children.at(-1)!.textContent).toBe("reifu の更新が終わってから更新できます");
  });

  it("offers the required update on the setup row", () => {
    setupDomStub();
    const base = makeReport();
    const report = { ...base, items: base.items.map((item) => item.id === "reifu"
      ? { ...item, status: "ok" as const } : item) };
    const onUpdateReifu = vi.fn().mockResolvedValue("reifu を v0.9.1 に更新しました");
    const dialog = showFirstRunSetupDialog({
      initialState: makeState(report), requiredReifuUpdate: () => required, onUpdateReifu,
    }) as unknown as TestElement;
    const row = dialog.find((node) => node.getAttribute("data-item-id") === "reifu")!;
    expect(row.find((node) => node.textContent === "更新が必要（今 v0.8.9、v0.9.0 以上が必要）")).toBeDefined();
    row.find((node) => node.textContent === "更新する")!.click();
    expect(onUpdateReifu).toHaveBeenCalledWith("0.9.0");
  });
});
