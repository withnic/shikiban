import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  type SetupCheckReport,
  type SetupLogEvent,
  type SetupStateEvent,
  onSetupLog,
  onSetupState,
  setupCancelInstall,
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
    winget_available: true,
    npm_available: false,
    git_identity_name: null,
    git_identity_email: null,
    ...overrides,
  };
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
  vi.mocked(setupCheck).mockImplementation(async () => makeReport());
});

afterEach(() => {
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
      initialState: { installing_item: null, batch_running: false, report },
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

  it("disables other install buttons during installation, supports cancel, and caps log view to 500 lines", async () => {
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

    let resolveInstall!: (val: { item: SetupCheckReport["items"][0]; report: SetupCheckReport; cancelled: boolean }) => void;
    vi.mocked(setupInstallItem).mockReturnValueOnce(
      new Promise((resolve) => {
        resolveInstall = resolve;
      }),
    );

    const report = makeReport();
    const dialog = showFirstRunSetupDialog({
      initialState: { installing_item: null, batch_running: false, report },
    }) as unknown as TestElement;
    await vi.waitFor(() => {
      expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(false);
    });

    const reifuRow = dialog.find((el) => el.getAttribute("data-item-id") === "reifu")!;
    const reifuBtn = reifuRow.find((el) => el.getAttribute("data-action") === "install")!;
    reifuBtn.click();

    // 導入中: 他の「入れる」「まとめて入れる」「再確認」「閉じる」が無効になり、「中止」が出る。
    const installingReport = structuredClone(report);
    installingReport.items.find((i) => i.id === "reifu")!.status = "installing";
    emitState({ installing_item: "reifu", batch_running: false, report: installingReport });

    const allInstallBtns = dialog.findAll((el) => el.getAttribute("data-action") === "install");
    expect(allInstallBtns.length).toBeGreaterThan(0);
    for (const btn of allInstallBtns) {
      expect(btn.disabled).toBe(true);
    }
    expect(dialog.find((el) => el.getAttribute("data-action") === "install-required")!.disabled).toBe(true);
    expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(true);
    expect(dialog.find((el) => el.getAttribute("data-action") === "close")!.disabled).toBe(true);

    const cancelBtn = dialog.find((el) => el.getAttribute("data-action") === "cancel")!;
    expect(cancelBtn).toBeDefined();
    expect(cancelBtn.disabled).toBe(false);

    // 520 行のログを送ると直近 500 行だけがログ欄に残る。
    for (let i = 1; i <= 520; i++) {
      emitLog({ item: "reifu", line: `log-line-${i}` });
    }
    const logPre = dialog.find((el) => el.tag === "pre" && el.className === "setup-log")!;
    const renderedLines = logPre.textContent.split("\n");
    expect(renderedLines).toHaveLength(500);
    expect(renderedLines[0]).toBe("log-line-21");
    expect(renderedLines[499]).toBe("log-line-520");

    // 中止ボタンを押すと setupCancelInstall が呼ばれ、注意文が出る。
    cancelBtn.click();
    await Promise.resolve();
    expect(setupCancelInstall).toHaveBeenCalledOnce();
    expect(dialog.allText()).toContain("winget が起動したインストーラーは止まらないことがあります");

    // 導入終了後にボタンが戻る。
    const afterReport = makeReport();
    resolveInstall({ item: afterReport.items[2]!, report: afterReport, cancelled: true });
    await Promise.resolve();
    await Promise.resolve();
    expect(dialog.find((el) => el.getAttribute("data-action") === "cancel")).toBeUndefined();
    expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(false);
    expect(dialog.find((el) => el.getAttribute("data-action") === "close")!.disabled).toBe(false);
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
    vi.mocked(setupSetGitIdentity).mockResolvedValue(configuredReport);

    const dialog = showFirstRunSetupDialog({
      initialState: { installing_item: null, batch_running: false, report: makeReport() },
    }) as unknown as TestElement;
    await vi.waitFor(() => {
      expect(dialog.find((el) => el.getAttribute("data-action") === "recheck")!.disabled).toBe(false);
    });

    expect(dialog.allText()).toContain("GitHub の noreply アドレスでもかまいません");
    const nameInput = dialog.find((el) => el.getAttribute("data-field") === "git-name")!;
    const emailInput = dialog.find((el) => el.getAttribute("data-field") === "git-email")!;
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
    vi.mocked(setupCheck).mockResolvedValue({
      ...report,
      items: report.items.filter((item) => item.id !== "agent_gemini"),
    });
    const dialog = showFirstRunSetupDialog({
      initialState: { installing_item: null, batch_running: false, report },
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
    vi.mocked(setupCheck).mockResolvedValue(makeReport());
    vi.mocked(setupInstallRequired).mockResolvedValue(makeReport());

    const dialog = showFirstRunSetupDialog() as unknown as TestElement;
    await vi.waitFor(() => expect(setupCheck).toHaveBeenCalledOnce());

    const batchBtn = dialog.find((el) => el.getAttribute("data-action") === "install-required")!;
    expect(batchBtn.disabled).toBe(false);
    batchBtn.click();
    await Promise.resolve();
    expect(setupInstallRequired).toHaveBeenCalledOnce();
  });
});
