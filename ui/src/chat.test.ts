import { afterEach, describe, expect, it, vi } from "vitest";
import type { ChatAgent, ChatEvent, ChatSendResult } from "./api";
import {
  CODEX_PLACEHOLDER_MESSAGE,
  EDIT_WARNING_MESSAGE,
  MAX_CHAT_ENTRY_CHARS,
  MAX_CHAT_INPUT_CHARS,
  MAX_CHAT_MESSAGES,
  RUN_ACTIVE_EDIT_BLOCK_MESSAGE,
  ChatController,
  computeChatLayoutState,
  createInitialChatLayoutState,
  renderChatPane,
  shouldSendOnKeydown,
} from "./chat";

interface MockEl {
  tag: string;
  id: string;
  className: string;
  textContent: string;
  value: string;
  name: string;
  type: string;
  checked: boolean;
  hidden: boolean;
  disabled: boolean;
  rows: number;
  placeholder: string;
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
  style: Record<string, string>;
  attrs: Record<string, string>;
  children: MockEl[];
  listeners: Map<string, Array<(ev?: unknown) => void>>;
  append(...nodes: MockEl[]): void;
  appendChild(node: MockEl): MockEl;
  replaceChildren(...nodes: MockEl[]): void;
  setAttribute(name: string, value: string): void;
  addEventListener(name: string, fn: (ev?: unknown) => void): void;
  dispatch(name: string, ev?: unknown): void;
  querySelector<T = MockEl>(selector: string): T | null;
  readonly ownerDocument: Document;
}

function createMockElement(tag: string, ownerDocument: Document): MockEl {
  const el: MockEl = {
    tag: tag.toLowerCase(),
    id: "",
    className: "",
    textContent: "",
    value: "",
    name: "",
    type: "",
    checked: false,
    hidden: false,
    disabled: false,
    rows: 0,
    placeholder: "",
    scrollTop: 0,
    scrollHeight: 0,
    clientHeight: 0,
    style: {},
    attrs: {},
    children: [],
    listeners: new Map(),
    ownerDocument,
    append(...nodes: MockEl[]) {
      el.children.push(...nodes);
    },
    appendChild(node: MockEl) {
      el.children.push(node);
      return node;
    },
    replaceChildren(...nodes: MockEl[]) {
      el.children = [...nodes];
    },
    setAttribute(name: string, value: string) {
      el.attrs[name] = value;
      if (name === "id") el.id = value;
    },
    addEventListener(name: string, fn: (ev?: unknown) => void) {
      const list = el.listeners.get(name) ?? [];
      list.push(fn);
      el.listeners.set(name, list);
    },
    dispatch(name: string, ev?: unknown) {
      for (const fn of el.listeners.get(name) ?? []) fn(ev);
    },
    querySelector<T = MockEl>(selector: string): T | null {
      const isId = selector.startsWith("#");
      const isClass = selector.startsWith(".");
      const key = selector.slice(1);
      const match = (node: MockEl): MockEl | null => {
        if (isId && node.id === key) return node;
        if (isClass && node.className.split(/\s+/).includes(key)) return node;
        for (const child of node.children) {
          const found = match(child);
          if (found !== null) return found;
        }
        return null;
      };
      return match(el) as T | null;
    },
  };
  return el;
}

function installMockDocument(): Document {
  const doc = {} as Document;
  Object.assign(doc, {
    createElement: (tag: string) => createMockElement(tag, doc),
    createDocumentFragment: () => createMockElement("#fragment", doc),
    createTextNode: (text: string) => {
      const el = createMockElement("#text", doc);
      el.textContent = text;
      return el;
    },
  });
  vi.stubGlobal("document", doc);
  return doc;
}

function collectText(node: MockEl): string {
  if (node.children.length === 0) return node.textContent;
  return node.textContent + node.children.map(collectText).join("");
}

function createHarness(options?: {
  send?: (
    project: string,
    agent: ChatAgent,
    message: string,
    allowEdit: boolean,
  ) => Promise<ChatSendResult>;
  isRunning?: (project: string) => boolean;
}) {
  const sendCalls: Array<{
    project: string;
    agent: ChatAgent;
    message: string;
    allowEdit: boolean;
  }> = [];
  const cancelCalls: Array<{ project: string; agent: ChatAgent }> = [];
  const resetCalls: Array<{ project: string; agent: ChatAgent }> = [];
  let changeCount = 0;

  const controller = new ChatController({
    send: async (project, agent, message, allowEdit) => {
      sendCalls.push({ project, agent, message, allowEdit });
      if (options?.send) {
        return options.send(project, agent, message, allowEdit);
      }
      return { turn: sendCalls.length };
    },
    cancel: async (project, agent) => {
      cancelCalls.push({ project, agent });
    },
    reset: async (project, agent) => {
      resetCalls.push({ project, agent });
    },
    formatError: (err) => (err instanceof Error ? err.message : String(err)),
    isProjectRunning: (project) => options?.isRunning?.(project) ?? false,
    onChange: () => {
      changeCount++;
    },
  });

  return {
    controller,
    sendCalls,
    cancelCalls,
    resetCalls,
    getChangeCount: () => changeCount,
  };
}

describe("ChatController", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("isolates conversations across projects and agents", async () => {
    const h = createHarness();
    const { controller } = h;
    const projA = "C:\\w\\alpha";
    const projB = "C:\\w\\beta";

    controller.setProject(projA);
    controller.setAgent("claude");
    controller.setDraft("Hello A-Claude");
    await controller.send();
    controller.handleEvent({
      project: projA,
      agent: "claude",
      turn: 1,
      kind: "delta",
      text: "Reply A-Claude",
    });
    controller.handleEvent({
      project: projA,
      agent: "claude",
      turn: 1,
      kind: "done",
      text: "",
    });

    // Switch to Antigravity on same project
    controller.setAgent("antigravity");
    expect(controller.getActiveConversation()?.messages).toEqual([]);
    controller.setAllowEdit(true);
    controller.setDraft("Hello A-Agy");
    await controller.send();
    controller.handleEvent({
      project: projA,
      agent: "antigravity",
      turn: 2,
      kind: "delta",
      text: "Reply A-Agy",
    });
    controller.handleEvent({
      project: projA,
      agent: "antigravity",
      turn: 2,
      kind: "done",
      text: "",
    });

    // Switch to project B, Claude
    controller.setProject(projB);
    controller.setAgent("claude");
    expect(controller.getActiveConversation()?.messages).toEqual([]);
    expect(controller.getActiveConversation()?.allowEdit).toBe(false);
    controller.setDraft("Hello B-Claude");
    await controller.send();

    // Return to project A, Claude -> history and permission intact
    controller.setProject(projA);
    controller.setAgent("claude");
    const convAClaude = controller.getActiveConversation()!;
    expect(convAClaude.allowEdit).toBe(false);
    expect(convAClaude.messages.map((m) => [m.role, m.text])).toEqual([
      ["user", "Hello A-Claude"],
      ["assistant", "Reply A-Claude"],
    ]);

    // Return to project A, Antigravity -> separate history and permission intact
    controller.setAgent("antigravity");
    const convAAgy = controller.getActiveConversation()!;
    expect(convAAgy.allowEdit).toBe(true);
    expect(convAAgy.messages.map((m) => [m.role, m.text])).toEqual([
      ["user", "Hello A-Agy"],
      ["assistant", "Reply A-Agy"],
    ]);
  });

  it("drops stale turn events and captures early events before send resolves", async () => {
    let resolveSend!: (res: ChatSendResult) => void;
    const h = createHarness({
      send: () =>
        new Promise<ChatSendResult>((resolve) => {
          resolveSend = resolve;
        }),
    });
    const { controller } = h;
    const proj = "C:\\w\\alpha";

    controller.setProject(proj);
    controller.setAgent("claude");
    controller.setDraft("first");
    const sendPromise = controller.send();

    // Event for turn 5 arrives before send() promise resolves -> must be accepted
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 5,
      kind: "delta",
      text: "early ",
    });
    // Event for another turn while turn 5 is active -> must be ignored
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 4,
      kind: "delta",
      text: "stale-4",
    });
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 6,
      kind: "delta",
      text: "wrong-6",
    });

    resolveSend({ turn: 5 });
    await sendPromise;

    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 5,
      kind: "delta",
      text: "part",
    });
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 5,
      kind: "done",
      text: "",
    });

    // Late event for already-completed turn 5 -> must be dropped
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 5,
      kind: "delta",
      text: "after-done",
    });
    // Older turn after completion -> must be dropped
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 3,
      kind: "error",
      text: "stale error",
    });

    const conv = controller.getActiveConversation()!;
    expect(conv.messages.map((m) => [m.role, m.text])).toEqual([
      ["user", "first"],
      ["assistant", "early part"],
    ]);

    // Reset invalidates in-flight turn from before reset
    controller.setDraft("second");
    const send2 = controller.send();
    await controller.reset();
    resolveSend({ turn: 10 });
    await send2;

    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 10,
      kind: "delta",
      text: "ghost-after-reset",
    });
    expect(controller.getActiveConversation()!.messages).toEqual([]);
  });

  it("prevents double send while awaiting response", async () => {
    let resolveSend!: (res: ChatSendResult) => void;
    const h = createHarness({
      send: () =>
        new Promise<ChatSendResult>((resolve) => {
          resolveSend = resolve;
        }),
    });
    const { controller, sendCalls } = h;
    controller.setProject("C:\\w\\alpha");
    controller.setDraft("msg");

    const p1 = controller.send();
    controller.setDraft("msg2");
    const sentSecond = await controller.send();

    expect(sentSecond).toBe(false);
    expect(sendCalls).toHaveLength(1);

    resolveSend({ turn: 1 });
    await p1;
    // Still sending until done/error/canceled event
    controller.setDraft("msg3");
    expect(await controller.send()).toBe(false);
    expect(sendCalls).toHaveLength(1);
  });

  it("defaults to readonly and blocks allow_edit while project is running", async () => {
    const running = new Set<string>(["C:\\w\\alpha"]);
    const h = createHarness({
      isRunning: (p) => running.has(p),
    });
    const { controller, sendCalls } = h;
    controller.setProject("C:\\w\\alpha");

    expect(controller.getActiveConversation()?.allowEdit).toBe(false);

    // Readonly works while running
    controller.setDraft("question");
    expect(controller.canSend().ok).toBe(true);
    expect(await controller.send()).toBe(true);
    expect(sendCalls).toHaveLength(1);
    controller.handleEvent({
      project: "C:\\w\\alpha",
      agent: "claude",
      turn: 1,
      kind: "done",
      text: "",
    });

    // Switch to allow_edit while running -> blocked with reason
    controller.setAllowEdit(true);
    controller.setDraft("edit request");
    const availability = controller.canSend();
    expect(availability.ok).toBe(false);
    expect(availability.reason).toBe(RUN_ACTIVE_EDIT_BLOCK_MESSAGE);
    expect(await controller.send()).toBe(false);
    expect(sendCalls).toHaveLength(1);

    // Once run finishes -> allow_edit works
    running.clear();
    expect(controller.canSend().ok).toBe(true);
    expect(await controller.send()).toBe(true);
    expect(sendCalls).toHaveLength(2);
    expect(sendCalls[1]?.allowEdit).toBe(true);
  });

  it("blocks codex tab and never calls chat_send", async () => {
    const doc = installMockDocument();
    const h = createHarness();
    const { controller, sendCalls } = h;
    controller.setProject("C:\\w\\alpha");
    controller.setAgent("codex");

    controller.setDraft("try codex");
    expect(controller.canSend().ok).toBe(false);
    expect(controller.canSend().reason).toBe(CODEX_PLACEHOLDER_MESSAGE);
    expect(await controller.send()).toBe(false);
    expect(sendCalls).toHaveLength(0);

    const container = createMockElement("aside", doc);
    renderChatPane(container as unknown as HTMLElement, controller, {
      onCollapse: () => undefined,
    });

    expect(collectText(container)).toContain(CODEX_PLACEHOLDER_MESSAGE);
    expect(container.querySelector<MockEl>("#chat-input")!.disabled).toBe(true);
    expect(container.querySelector<MockEl>("#chat-send-btn")!.disabled).toBe(true);
    expect(container.querySelector<MockEl>("#chat-perm-readonly")!.disabled).toBe(true);
    expect(container.querySelector<MockEl>("#chat-perm-edit")!.disabled).toBe(true);
    expect(container.querySelector<MockEl>("#chat-reset-btn")!.disabled).toBe(true);
  });

  it("enforces message count and character limits", async () => {
    const h = createHarness();
    const { controller, sendCalls } = h;
    const proj = "C:\\w\\alpha";
    controller.setProject(proj);

    // Whitespace only
    controller.setDraft("   \n\t ");
    expect(controller.canSend().ok).toBe(false);
    expect(await controller.send()).toBe(false);
    expect(sendCalls).toHaveLength(0);

    // Over 20,000 chars
    controller.setDraft("あ".repeat(MAX_CHAT_INPUT_CHARS + 1));
    expect(controller.canSend().ok).toBe(false);
    expect(controller.canSend().reason).toContain("20,000");
    expect(await controller.send()).toBe(false);
    expect(sendCalls).toHaveLength(0);

    // Exactly 20,000 chars succeeds
    controller.setDraft("あ".repeat(MAX_CHAT_INPUT_CHARS));
    expect(controller.canSend().ok).toBe(true);
    expect(await controller.send()).toBe(true);
    expect(sendCalls).toHaveLength(1);

    // Response entry truncated at 200,000 chars
    const huge = "x".repeat(MAX_CHAT_ENTRY_CHARS + 500);
    controller.handleEvent({
      project: proj,
      agent: "claude",
      turn: 1,
      kind: "delta",
      text: huge,
    });
    const conv = controller.getActiveConversation()!;
    const assistantMsg = conv.messages.find((m) => m.role === "assistant")!;
    expect(assistantMsg.text.length).toBe(MAX_CHAT_ENTRY_CHARS);
    expect(assistantMsg.truncated).toBe(true);

    // Message count capped at 200
    for (let i = 0; i < MAX_CHAT_MESSAGES + 15; i++) {
      const ev: ChatEvent = {
        project: proj,
        agent: "claude",
        turn: 1,
        kind: "tool",
        text: `tool-${i}`,
      };
      controller.handleEvent(ev);
    }
    expect(conv.messages.length).toBe(MAX_CHAT_MESSAGES);
    expect(conv.messages[conv.messages.length - 1]?.text).toBe(
      `tool-${MAX_CHAT_MESSAGES + 14}`,
    );
  });

  it("handles cancel and reset IPCs", async () => {
    const h = createHarness();
    const { controller, cancelCalls, resetCalls } = h;
    const proj = "C:\\w\\alpha";
    controller.setProject(proj);
    controller.setDraft("hello");
    await controller.send();

    await controller.cancel();
    expect(cancelCalls).toEqual([{ project: proj, agent: "claude" }]);

    await controller.reset();
    expect(resetCalls).toEqual([{ project: proj, agent: "claude" }]);
    expect(controller.getActiveConversation()!.messages).toEqual([]);
    expect(controller.getActiveConversation()!.sending).toBe(false);
  });
});

describe("chat keydown and UI rendering", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("sends only on plain Enter, never on IME composition or Shift+Enter", () => {
    expect(shouldSendOnKeydown({ key: "Enter", shiftKey: false, isComposing: false })).toBe(true);
    expect(shouldSendOnKeydown({ key: "Enter", shiftKey: true, isComposing: false })).toBe(false);
    expect(shouldSendOnKeydown({ key: "Enter", shiftKey: false, isComposing: true })).toBe(false);
    expect(shouldSendOnKeydown({ key: "Enter", shiftKey: false, keyCode: 229 })).toBe(false);
    expect(shouldSendOnKeydown({ key: "a", shiftKey: false, isComposing: false })).toBe(false);
  });

  it("keeps edit warning visible when allow_edit is selected and displays run blocker", () => {
    const doc = installMockDocument();
    const h = createHarness({ isRunning: () => true });
    const { controller } = h;
    controller.setProject("C:\\w\\alpha");

    const container = createMockElement("aside", doc);
    renderChatPane(container as unknown as HTMLElement, controller, {
      onCollapse: () => undefined,
    });

    const editWarning = container.querySelector<MockEl>("#chat-edit-warning")!;
    const blocker = container.querySelector<MockEl>("#chat-blocker")!;
    expect(editWarning.hidden).toBe(true);
    expect(blocker.hidden).toBe(true);

    controller.setAllowEdit(true);
    renderChatPane(container as unknown as HTMLElement, controller, {
      onCollapse: () => undefined,
    });
    expect(editWarning.hidden).toBe(false);
    expect(editWarning.textContent).toBe(EDIT_WARNING_MESSAGE);
    expect(blocker.hidden).toBe(false);
    expect(blocker.textContent).toBe(RUN_ACTIVE_EDIT_BLOCK_MESSAGE);

    // Pressing Enter while composing must not send
    const input = container.querySelector<MockEl>("#chat-input")!;
    input.value = "draft";
    input.dispatch("input");
    const preventDefault = vi.fn();
    input.dispatch("keydown", { key: "Enter", shiftKey: false, isComposing: true, preventDefault });
    expect(preventDefault).not.toHaveBeenCalled();
    expect(h.sendCalls).toHaveLength(0);
  });

  it("collapses by default below 1200px width", () => {
    const wide = createInitialChatLayoutState(1440);
    expect(wide).toEqual({ narrow: false, collapsed: false });

    const narrow = createInitialChatLayoutState(1199);
    expect(narrow).toEqual({ narrow: true, collapsed: true });

    const shrunk = computeChatLayoutState(1100, { narrow: false, collapsed: false });
    expect(shrunk).toEqual({ narrow: true, collapsed: true });

    const openedInNarrow = { narrow: true, collapsed: false };
    expect(computeChatLayoutState(1050, openedInNarrow)).toEqual({
      narrow: true,
      collapsed: false,
    });
  });
});

describe("送れなかったときの本文", () => {
  it("断られた本文を入力欄に戻す", async () => {
    const controller = new ChatController({
      send: vi.fn().mockRejectedValue(new Error("busy")),
      cancel: vi.fn(),
      reset: vi.fn(),
      formatError: () => "応答待ちです",
      isProjectRunning: () => false,
    });
    controller.setProject("C:\\p");
    controller.setAgent("claude");
    controller.setDraft("長い相談");
    expect(await controller.send()).toBe(false);
    const conv = controller.getActiveConversation()!;
    expect(conv.draft).toBe("長い相談");
    expect(conv.sending).toBe(false);
    expect(conv.messages.map((m) => m.role)).toEqual(["user", "error"]);
  });
});
