import type { ChatAgent, ChatEvent, ChatSendResult } from "./api";
import { renderMarkdownInto } from "./markdown";
import { normalizePathKey } from "./projects";

export const CHAT_AGENTS: readonly ChatAgent[] = ["codex", "claude", "antigravity"];

export const CHAT_AGENT_LABELS: Record<ChatAgent, string> = {
  codex: "Codex",
  claude: "Claude",
  antigravity: "Antigravity",
};

/** 入力欄の文字数上限（仕様 022 §3.6）。 */
export const MAX_CHAT_INPUT_CHARS = 20_000;

/** 1 会話あたり画面に残す件数上限（仕様 022 §3.6）。 */
export const MAX_CHAT_MESSAGES = 200;

/** 1 件あたり画面に残す文字数上限（仕様 022 §3.6）。 */
export const MAX_CHAT_ENTRY_CHARS = 200_000;

/** この幅未満では右の列を既定で畳み、開いたときは中央の上に重ねる（仕様 022 §3.7）。 */
export const CHAT_OVERLAY_BREAKPOINT = 1200;

export const CODEX_PLACEHOLDER_MESSAGE = "Codex のチャットは準備中です";
export const EDIT_WARNING_MESSAGE =
  "「編集も許可」が有効です。AI がプロジェクト内のファイルを変更することがあります。";
export const RUN_ACTIVE_EDIT_BLOCK_MESSAGE =
  "このプロジェクトではランを実行中のため、「編集も許可」では送信できません。「相談だけ」に切り替えると送信できます。";

export type ChatMessageRole = "user" | "assistant" | "tool" | "notice" | "error" | "canceled";

export interface ChatMessage {
  id: number;
  role: ChatMessageRole;
  text: string;
  turn?: number;
  truncated?: boolean;
}

export interface ChatConversation {
  messages: ChatMessage[];
  allowEdit: boolean;
  draft: string;
  sending: boolean;
  pendingStart: boolean;
  activeTurn: number | null;
  minAcceptedTurn: number;
  resetGeneration: number;
}

export interface ChatSendAvailability {
  ok: boolean;
  reason: string | null;
}

export interface ChatLayoutState {
  narrow: boolean;
  collapsed: boolean;
}

export interface ChatApi {
  send: (
    project: string,
    agent: ChatAgent,
    message: string,
    allowEdit: boolean,
  ) => Promise<ChatSendResult>;
  cancel: (project: string, agent: ChatAgent) => Promise<void>;
  reset: (project: string, agent: ChatAgent) => Promise<void>;
  formatError: (err: unknown) => string;
  isProjectRunning: (project: string) => boolean;
  onChange?: () => void;
}

export function isChatAgentAvailable(agent: ChatAgent): boolean {
  return agent !== "codex";
}

/** Rust の `str::chars().count()` に合わせて Unicode コードポイント数で数える。 */
export function countChars(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        i++;
      }
    }
    count++;
  }
  return count;
}

/** 上限超過時のみコードポイント単位で切り詰める。 */
export function truncateChars(
  text: string,
  maxChars: number,
): { text: string; truncated: boolean } {
  if (text.length <= maxChars) {
    return { text, truncated: false };
  }
  let count = 0;
  let end = 0;
  while (end < text.length && count < maxChars) {
    const code = text.charCodeAt(end);
    if (code >= 0xd800 && code <= 0xdbff && end + 1 < text.length) {
      const next = text.charCodeAt(end + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        end += 2;
        count++;
        continue;
      }
    }
    end++;
    count++;
  }
  if (end >= text.length) {
    return { text, truncated: false };
  }
  return { text: text.slice(0, end), truncated: true };
}

/** 通常の Enter だけで送信する（Shift+Enter と IME 変換確定の Enter では送らない）。 */
export function shouldSendOnKeydown(event: {
  key: string;
  shiftKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
}): boolean {
  return (
    event.key === "Enter" &&
    !event.shiftKey &&
    !event.isComposing &&
    event.keyCode !== 229
  );
}

export function createInitialChatLayoutState(width: number): ChatLayoutState {
  const narrow = width < CHAT_OVERLAY_BREAKPOINT;
  return { narrow, collapsed: narrow };
}

export function computeChatLayoutState(
  width: number,
  prev: ChatLayoutState,
): ChatLayoutState {
  const narrow = width < CHAT_OVERLAY_BREAKPOINT;
  if (narrow && !prev.narrow) {
    return { narrow: true, collapsed: true };
  }
  if (narrow === prev.narrow) {
    return prev;
  }
  return { narrow, collapsed: prev.collapsed };
}

function makeConversationKey(project: string, agent: ChatAgent): string {
  return `${normalizePathKey(project)}\0${agent}`;
}

function createEmptyConversation(): ChatConversation {
  return {
    messages: [],
    allowEdit: false,
    draft: "",
    sending: false,
    pendingStart: false,
    activeTurn: null,
    minAcceptedTurn: 0,
    resetGeneration: 0,
  };
}

function pushMessage(conv: ChatConversation, message: ChatMessage): void {
  conv.messages.push(message);
  if (conv.messages.length > MAX_CHAT_MESSAGES) {
    conv.messages.splice(0, conv.messages.length - MAX_CHAT_MESSAGES);
  }
}

export class ChatController {
  private readonly api: ChatApi;
  private readonly conversations = new Map<string, ChatConversation>();
  private activeProject: string | null = null;
  private activeAgent: ChatAgent = "claude";
  private nextMessageId = 1;

  constructor(api: ChatApi) {
    this.api = api;
  }

  getActiveProject(): string | null {
    return this.activeProject;
  }

  getActiveAgent(): ChatAgent {
    return this.activeAgent;
  }

  setProject(project: string | null): void {
    if (this.activeProject === project) return;
    if (
      this.activeProject !== null &&
      project !== null &&
      normalizePathKey(this.activeProject) === normalizePathKey(project)
    ) {
      this.activeProject = project;
      return;
    }
    this.activeProject = project;
    this.notify();
  }

  setAgent(agent: ChatAgent): void {
    if (this.activeAgent === agent) return;
    this.activeAgent = agent;
    this.notify();
  }

  getConversation(project: string, agent: ChatAgent): ChatConversation {
    const key = makeConversationKey(project, agent);
    const existing = this.conversations.get(key);
    if (existing !== undefined) return existing;
    const created = createEmptyConversation();
    this.conversations.set(key, created);
    return created;
  }

  getActiveConversation(): ChatConversation | null {
    if (this.activeProject === null) return null;
    return this.getConversation(this.activeProject, this.activeAgent);
  }

  isActiveProjectRunning(): boolean {
    if (this.activeProject === null) return false;
    return this.api.isProjectRunning(this.activeProject);
  }

  setAllowEdit(allowEdit: boolean): void {
    if (this.activeProject === null || !isChatAgentAvailable(this.activeAgent)) return;
    const conv = this.getConversation(this.activeProject, this.activeAgent);
    if (conv.allowEdit === allowEdit) return;
    conv.allowEdit = allowEdit;
    this.notify();
  }

  setDraft(text: string): void {
    if (this.activeProject === null || !isChatAgentAvailable(this.activeAgent)) return;
    const conv = this.getConversation(this.activeProject, this.activeAgent);
    conv.draft = text;
  }

  canSend(
    project: string | null = this.activeProject,
    agent: ChatAgent = this.activeAgent,
  ): ChatSendAvailability {
    if (project === null) {
      return { ok: false, reason: "プロジェクトを選択してください。" };
    }
    if (!isChatAgentAvailable(agent)) {
      return { ok: false, reason: CODEX_PLACEHOLDER_MESSAGE };
    }
    const conv = this.getConversation(project, agent);
    if (conv.sending) {
      return { ok: false, reason: null };
    }
    if (conv.allowEdit && this.api.isProjectRunning(project)) {
      return { ok: false, reason: RUN_ACTIVE_EDIT_BLOCK_MESSAGE };
    }
    const trimmed = conv.draft.trim();
    if (trimmed.length === 0) {
      return { ok: false, reason: null };
    }
    if (countChars(conv.draft) > MAX_CHAT_INPUT_CHARS) {
      return {
        ok: false,
        reason: `メッセージが上限（${MAX_CHAT_INPUT_CHARS.toLocaleString("ja-JP")} 文字）を超えています`,
      };
    }
    return { ok: true, reason: null };
  }

  /** 編集禁止や文字数上限など、入力が空・送信中以外で送れない理由を返す。 */
  getBlockerReason(
    project: string | null = this.activeProject,
    agent: ChatAgent = this.activeAgent,
  ): string | null {
    if (project === null || !isChatAgentAvailable(agent)) return null;
    const conv = this.getConversation(project, agent);
    if (conv.allowEdit && this.api.isProjectRunning(project)) {
      return RUN_ACTIVE_EDIT_BLOCK_MESSAGE;
    }
    if (countChars(conv.draft) > MAX_CHAT_INPUT_CHARS) {
      return `メッセージが上限（${MAX_CHAT_INPUT_CHARS.toLocaleString("ja-JP")} 文字）を超えています`;
    }
    return null;
  }

  async send(): Promise<boolean> {
    const project = this.activeProject;
    const agent = this.activeAgent;
    if (project === null || !this.canSend(project, agent).ok) {
      return false;
    }

    const conv = this.getConversation(project, agent);
    const text = conv.draft;
    const allowEdit = conv.allowEdit;
    const gen = conv.resetGeneration;

    const truncated = truncateChars(text, MAX_CHAT_ENTRY_CHARS);
    pushMessage(conv, {
      id: this.nextMessageId++,
      role: "user",
      text: truncated.text,
      truncated: truncated.truncated || undefined,
    });
    conv.draft = "";
    conv.sending = true;
    conv.pendingStart = true;
    conv.activeTurn = null;
    this.notify();

    try {
      const res = await this.api.send(project, agent, text, allowEdit);
      if (conv.resetGeneration !== gen) {
        conv.minAcceptedTurn = Math.max(conv.minAcceptedTurn, res.turn);
        return true;
      }
      conv.pendingStart = false;
      if (res.turn > conv.minAcceptedTurn && conv.activeTurn === null) {
        conv.activeTurn = res.turn;
      }
      this.notify();
      return true;
    } catch (err) {
      if (conv.resetGeneration === gen) {
        conv.sending = false;
        conv.pendingStart = false;
        conv.activeTurn = null;
        // 送れなかった文を書き直さなくて済むよう、入力欄に戻す。
        if (conv.draft === "") conv.draft = text;
        pushMessage(conv, {
          id: this.nextMessageId++,
          role: "error",
          text: this.api.formatError(err),
        });
        this.notify();
      }
      return false;
    }
  }

  handleEvent(event: ChatEvent): void {
    const key = makeConversationKey(event.project, event.agent);
    const conv = this.conversations.get(key);
    if (conv === undefined) return;
    if (event.turn <= conv.minAcceptedTurn) return;
    if (conv.activeTurn !== null && event.turn !== conv.activeTurn) return;
    if (conv.activeTurn === null) {
      if (!conv.pendingStart) return;
      conv.activeTurn = event.turn;
    }

    switch (event.kind) {
      case "delta": {
        if (event.text.length === 0) return;
        const last = conv.messages[conv.messages.length - 1];
        if (last !== undefined && last.role === "assistant" && last.turn === event.turn) {
          if (last.truncated) return;
          const combined = truncateChars(last.text + event.text, MAX_CHAT_ENTRY_CHARS);
          last.text = combined.text;
          if (combined.truncated) {
            last.truncated = true;
          }
        } else {
          const truncated = truncateChars(event.text, MAX_CHAT_ENTRY_CHARS);
          pushMessage(conv, {
            id: this.nextMessageId++,
            role: "assistant",
            text: truncated.text,
            turn: event.turn,
            truncated: truncated.truncated || undefined,
          });
        }
        this.notify();
        return;
      }
      case "tool": {
        if (event.text.length === 0) return;
        const truncated = truncateChars(event.text, MAX_CHAT_ENTRY_CHARS);
        pushMessage(conv, {
          id: this.nextMessageId++,
          role: "tool",
          text: truncated.text,
          turn: event.turn,
          truncated: truncated.truncated || undefined,
        });
        this.notify();
        return;
      }
      case "notice": {
        if (event.text.length === 0) return;
        const truncated = truncateChars(event.text, MAX_CHAT_ENTRY_CHARS);
        pushMessage(conv, {
          id: this.nextMessageId++,
          role: "notice",
          text: truncated.text,
          turn: event.turn,
          truncated: truncated.truncated || undefined,
        });
        this.notify();
        return;
      }
      case "done": {
        conv.minAcceptedTurn = Math.max(conv.minAcceptedTurn, event.turn);
        conv.sending = false;
        conv.pendingStart = false;
        conv.activeTurn = null;
        if (
          event.text.length > 0 &&
          !conv.messages.some((m) => m.role === "assistant" && m.turn === event.turn)
        ) {
          const truncated = truncateChars(event.text, MAX_CHAT_ENTRY_CHARS);
          pushMessage(conv, {
            id: this.nextMessageId++,
            role: "assistant",
            text: truncated.text,
            turn: event.turn,
            truncated: truncated.truncated || undefined,
          });
        }
        this.notify();
        return;
      }
      case "error": {
        conv.minAcceptedTurn = Math.max(conv.minAcceptedTurn, event.turn);
        conv.sending = false;
        conv.pendingStart = false;
        conv.activeTurn = null;
        const truncated = truncateChars(event.text || "エラーが発生しました", MAX_CHAT_ENTRY_CHARS);
        pushMessage(conv, {
          id: this.nextMessageId++,
          role: "error",
          text: truncated.text,
          turn: event.turn,
          truncated: truncated.truncated || undefined,
        });
        this.notify();
        return;
      }
      case "canceled": {
        conv.minAcceptedTurn = Math.max(conv.minAcceptedTurn, event.turn);
        conv.sending = false;
        conv.pendingStart = false;
        conv.activeTurn = null;
        const truncated = truncateChars(event.text || "停止しました", MAX_CHAT_ENTRY_CHARS);
        pushMessage(conv, {
          id: this.nextMessageId++,
          role: "canceled",
          text: truncated.text,
          turn: event.turn,
          truncated: truncated.truncated || undefined,
        });
        this.notify();
        return;
      }
    }
  }

  async cancel(): Promise<void> {
    const project = this.activeProject;
    const agent = this.activeAgent;
    if (project === null || !isChatAgentAvailable(agent)) return;
    const conv = this.getConversation(project, agent);
    if (!conv.sending) return;
    try {
      await this.api.cancel(project, agent);
    } catch (err) {
      pushMessage(conv, {
        id: this.nextMessageId++,
        role: "error",
        text: this.api.formatError(err),
      });
      this.notify();
    }
  }

  async reset(): Promise<void> {
    const project = this.activeProject;
    const agent = this.activeAgent;
    if (project === null || !isChatAgentAvailable(agent)) return;
    const conv = this.getConversation(project, agent);
    if (conv.activeTurn !== null) {
      conv.minAcceptedTurn = Math.max(conv.minAcceptedTurn, conv.activeTurn);
    }
    conv.resetGeneration++;
    conv.messages = [];
    conv.sending = false;
    conv.pendingStart = false;
    conv.activeTurn = null;
    this.notify();
    try {
      await this.api.reset(project, agent);
    } catch (err) {
      pushMessage(conv, {
        id: this.nextMessageId++,
        role: "error",
        text: this.api.formatError(err),
      });
      this.notify();
    }
  }

  removeProject(project: string): void {
    const prefix = `${normalizePathKey(project)}\0`;
    for (const key of Array.from(this.conversations.keys())) {
      if (key.startsWith(prefix)) {
        this.conversations.delete(key);
      }
    }
  }

  isProjectSending(project: string): boolean {
    const prefix = `${normalizePathKey(project)}\0`;
    for (const [key, conv] of this.conversations.entries()) {
      if (key.startsWith(prefix) && conv.sending) {
        return true;
      }
    }
    return false;
  }

  private notify(): void {
    this.api.onChange?.();
  }
}

export interface ChatPaneCallbacks {
  onCollapse: () => void;
}

interface ChatPaneElements {
  resetBtn: HTMLButtonElement;
  collapseBtn: HTMLButtonElement;
  tabButtons: Map<ChatAgent, HTMLButtonElement>;
  readonlyRadio: HTMLInputElement;
  editRadio: HTMLInputElement;
  messagesEl: HTMLDivElement;
  editWarningEl: HTMLDivElement;
  blockerEl: HTMLDivElement;
  inputEl: HTMLTextAreaElement;
  charCountEl: HTMLSpanElement;
  sendBtn: HTMLButtonElement;
  stopBtn: HTMLButtonElement;
}

/** 直前に描いた会話の内容。同じなら作り直さず、文字の選択を保つ。 */
const renderedMessagesKey = new WeakMap<HTMLElement, string>();
const messageElements = new WeakMap<ChatMessage, { text: string; element: HTMLElement }>();

function messageElement(msg: ChatMessage): HTMLElement {
  const cached = messageElements.get(msg);
  if (cached !== undefined && cached.text === msg.text) return cached.element;
  const element = renderMessageElement(msg);
  messageElements.set(msg, { text: msg.text, element });
  return element;
}

const paneElementsMap = new WeakMap<HTMLElement, ChatPaneElements>();

function buildChatPaneSkeleton(
  container: HTMLElement,
  controller: ChatController,
  callbacks: ChatPaneCallbacks,
): ChatPaneElements {
  container.replaceChildren();

  const header = document.createElement("header");
  header.className = "chat-header";

  const title = document.createElement("h2");
  title.className = "chat-title";
  title.textContent = "AI チャット";

  const headerActions = document.createElement("div");
  headerActions.className = "chat-header-actions";

  const resetBtn = document.createElement("button");
  resetBtn.id = "chat-reset-btn";
  resetBtn.type = "button";
  resetBtn.className = "btn";
  resetBtn.textContent = "新しい会話";
  resetBtn.addEventListener("click", () => {
    void controller.reset();
  });

  const collapseBtn = document.createElement("button");
  collapseBtn.id = "chat-collapse-btn";
  collapseBtn.type = "button";
  collapseBtn.className = "btn";
  collapseBtn.setAttribute("aria-label", "AI チャットを畳む");
  collapseBtn.textContent = "畳む";
  collapseBtn.addEventListener("click", () => {
    callbacks.onCollapse();
  });

  headerActions.append(resetBtn, collapseBtn);
  header.append(title, headerActions);

  const tabBar = document.createElement("div");
  tabBar.className = "chat-tabs";
  tabBar.setAttribute("role", "tablist");
  tabBar.setAttribute("aria-label", "AI チャットの切り替え");

  const tabButtons = new Map<ChatAgent, HTMLButtonElement>();
  for (const agent of CHAT_AGENTS) {
    const btn = document.createElement("button");
    btn.id = `chat-tab-${agent}`;
    btn.type = "button";
    btn.setAttribute("role", "tab");
    btn.className = "chat-tab";
    btn.textContent = CHAT_AGENT_LABELS[agent];
    btn.addEventListener("click", () => {
      controller.setAgent(agent);
    });
    tabButtons.set(agent, btn);
    tabBar.appendChild(btn);
  }

  const permBar = document.createElement("div");
  permBar.className = "chat-permissions";
  permBar.setAttribute("role", "radiogroup");
  permBar.setAttribute("aria-label", "チャットの権限");

  const readonlyLabel = document.createElement("label");
  readonlyLabel.className = "chat-perm-option";
  const readonlyRadio = document.createElement("input");
  readonlyRadio.id = "chat-perm-readonly";
  readonlyRadio.type = "radio";
  readonlyRadio.name = "chat-permission";
  readonlyRadio.value = "readonly";
  readonlyRadio.addEventListener("change", () => {
    if (readonlyRadio.checked) {
      controller.setAllowEdit(false);
    }
  });
  const readonlyText = document.createElement("span");
  readonlyText.textContent = "相談だけ";
  readonlyLabel.append(readonlyRadio, readonlyText);

  const editLabel = document.createElement("label");
  editLabel.className = "chat-perm-option";
  const editRadio = document.createElement("input");
  editRadio.id = "chat-perm-edit";
  editRadio.type = "radio";
  editRadio.name = "chat-permission";
  editRadio.value = "edit";
  editRadio.addEventListener("change", () => {
    if (editRadio.checked) {
      controller.setAllowEdit(true);
    }
  });
  const editText = document.createElement("span");
  editText.textContent = "編集も許可";
  editLabel.append(editRadio, editText);

  permBar.append(readonlyLabel, editLabel);

  const messagesEl = document.createElement("div");
  messagesEl.id = "chat-messages";
  messagesEl.className = "chat-messages";
  messagesEl.setAttribute("aria-live", "polite");

  const composer = document.createElement("div");
  composer.className = "chat-composer";

  const editWarningEl = document.createElement("div");
  editWarningEl.id = "chat-edit-warning";
  editWarningEl.className = "chat-edit-warning";
  editWarningEl.setAttribute("role", "alert");
  editWarningEl.textContent = EDIT_WARNING_MESSAGE;
  editWarningEl.hidden = true;

  const blockerEl = document.createElement("div");
  blockerEl.id = "chat-blocker";
  blockerEl.className = "chat-blocker";
  blockerEl.setAttribute("role", "status");
  blockerEl.hidden = true;

  const inputEl = document.createElement("textarea");
  inputEl.id = "chat-input";
  inputEl.className = "chat-input";
  inputEl.rows = 3;
  inputEl.placeholder = "メッセージを入力（Enter で送信 / Shift+Enter で改行）";

  const controlsRow = document.createElement("div");
  controlsRow.className = "chat-controls";

  const charCountEl = document.createElement("span");
  charCountEl.id = "chat-char-count";
  charCountEl.className = "chat-char-count";

  const btnGroup = document.createElement("div");
  btnGroup.className = "chat-btn-group";

  const stopBtn = document.createElement("button");
  stopBtn.id = "chat-stop-btn";
  stopBtn.type = "button";
  stopBtn.className = "btn btn-danger-outline";
  stopBtn.textContent = "停止";
  stopBtn.addEventListener("click", () => {
    void controller.cancel();
  });

  const sendBtn = document.createElement("button");
  sendBtn.id = "chat-send-btn";
  sendBtn.type = "button";
  sendBtn.className = "btn btn-primary";
  sendBtn.textContent = "送信";
  sendBtn.addEventListener("click", () => {
    void controller.send();
  });

  btnGroup.append(stopBtn, sendBtn);
  controlsRow.append(charCountEl, btnGroup);
  composer.append(editWarningEl, blockerEl, inputEl, controlsRow);

  const elements: ChatPaneElements = {
    resetBtn,
    collapseBtn,
    tabButtons,
    readonlyRadio,
    editRadio,
    messagesEl,
    editWarningEl,
    blockerEl,
    inputEl,
    charCountEl,
    sendBtn,
    stopBtn,
  };

  inputEl.addEventListener("input", () => {
    controller.setDraft(inputEl.value);
    syncComposerControls(elements, controller);
  });

  inputEl.addEventListener("keydown", (event) => {
    if (shouldSendOnKeydown(event)) {
      event.preventDefault();
      void controller.send();
    }
  });

  container.append(header, tabBar, permBar, messagesEl, composer);
  paneElementsMap.set(container, elements);
  return elements;
}

function syncComposerControls(
  elements: ChatPaneElements,
  controller: ChatController,
): void {
  const project = controller.getActiveProject();
  const agent = controller.getActiveAgent();
  const available = isChatAgentAvailable(agent);
  const conv = controller.getActiveConversation();
  const draftLen = conv ? countChars(conv.draft) : 0;

  const canSend = controller.canSend(project, agent);
  const blocker = controller.getBlockerReason(project, agent);

  elements.editWarningEl.hidden = !(project !== null && available && conv?.allowEdit);
  elements.blockerEl.hidden = blocker === null;
  elements.blockerEl.textContent = blocker ?? "";

  elements.inputEl.disabled = project === null || !available;
  elements.sendBtn.disabled = !canSend.ok;
  elements.stopBtn.disabled = !(project !== null && available && conv?.sending);

  if (project === null || !available) {
    elements.charCountEl.textContent = "";
    elements.charCountEl.className = "chat-char-count";
  } else {
    elements.charCountEl.textContent = `${draftLen.toLocaleString("ja-JP")} / ${MAX_CHAT_INPUT_CHARS.toLocaleString("ja-JP")}`;
    elements.charCountEl.className =
      draftLen > MAX_CHAT_INPUT_CHARS ? "chat-char-count over-limit" : "chat-char-count";
  }
}

function renderMessageElement(msg: ChatMessage): HTMLElement {
  const item = document.createElement("div");
  item.className = `chat-msg chat-msg-${msg.role}`;

  if (msg.role === "assistant") {
    const body = document.createElement("div");
    body.className = "chat-msg-body markdown-body";
    renderMarkdownInto(body, msg.text);
    item.appendChild(body);
  } else {
    const body = document.createElement("div");
    body.className = "chat-msg-body";
    body.textContent = msg.text;
    item.appendChild(body);
  }

  if (msg.truncated) {
    const note = document.createElement("div");
    note.className = "chat-msg-truncated";
    note.textContent = `（上限 ${MAX_CHAT_ENTRY_CHARS.toLocaleString("ja-JP")} 文字で切り詰めました）`;
    item.appendChild(note);
  }

  return item;
}

export function renderChatPane(
  container: HTMLElement,
  controller: ChatController,
  callbacks: ChatPaneCallbacks,
): void {
  const elements =
    paneElementsMap.get(container) ??
    buildChatPaneSkeleton(container, controller, callbacks);

  const project = controller.getActiveProject();
  const agent = controller.getActiveAgent();
  const available = isChatAgentAvailable(agent);
  const conv = controller.getActiveConversation();

  for (const [id, btn] of elements.tabButtons.entries()) {
    const active = id === agent;
    btn.setAttribute("aria-selected", active ? "true" : "false");
    btn.className = active ? "chat-tab active" : "chat-tab";
  }

  const permDisabled = project === null || !available;
  elements.readonlyRadio.disabled = permDisabled;
  elements.editRadio.disabled = permDisabled;
  elements.readonlyRadio.checked = !(conv?.allowEdit ?? false);
  elements.editRadio.checked = Boolean(conv?.allowEdit);
  elements.resetBtn.disabled = project === null || !available;

  const messagesKey = JSON.stringify([
    project,
    agent,
    conv?.sending ?? false,
    conv?.messages.map((msg) => [msg.id, msg.text.length]) ?? [],
  ]);
  if (renderedMessagesKey.get(container) !== messagesKey) {
    renderedMessagesKey.set(container, messagesKey);
    renderMessages(elements, project, agent, available, conv);
  }

  const desiredDraft = conv && available ? conv.draft : "";
  if (elements.inputEl.value !== desiredDraft) {
    elements.inputEl.value = desiredDraft;
  }

  syncComposerControls(elements, controller);
}

function renderMessages(
  elements: ChatPaneElements,
  project: string | null,
  agent: ChatAgent,
  available: boolean,
  conv: ChatConversation | null,
): void {
  // スクロール末尾付近にいるときだけ自動追従する
  const distanceFromBottom =
    elements.messagesEl.scrollHeight -
    elements.messagesEl.scrollTop -
    elements.messagesEl.clientHeight;
  const stickToBottom = distanceFromBottom <= 48;

  elements.messagesEl.replaceChildren();
  if (!available) {
    const placeholder = document.createElement("p");
    placeholder.className = "chat-empty";
    placeholder.textContent = CODEX_PLACEHOLDER_MESSAGE;
    elements.messagesEl.appendChild(placeholder);
  } else if (project === null) {
    const empty = document.createElement("p");
    empty.className = "chat-empty";
    empty.textContent = "左の一覧からプロジェクトを選択するとチャットできます。";
    elements.messagesEl.appendChild(empty);
  } else if (conv === null || conv.messages.length === 0) {
    const empty = document.createElement("p");
    empty.className = "chat-empty";
    empty.textContent = `${CHAT_AGENT_LABELS[agent]} にこのプロジェクトについて質問できます。`;
    elements.messagesEl.appendChild(empty);
  } else {
    for (const msg of conv.messages) {
      elements.messagesEl.appendChild(messageElement(msg));
    }
  }

  if (conv?.sending) {
    const status = document.createElement("div");
    status.className = "chat-typing";
    status.textContent = `${CHAT_AGENT_LABELS[agent]} が応答中…`;
    elements.messagesEl.appendChild(status);
  }

  if (stickToBottom) {
    elements.messagesEl.scrollTop = elements.messagesEl.scrollHeight;
  }
}
