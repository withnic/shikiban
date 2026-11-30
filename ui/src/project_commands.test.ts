import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ProjectCommand } from "./api";
import { projectCommandToast, renderProjectCommands } from "./project_commands";

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  textContent = "";
  title = "";
  type = "";
  className = "";

  constructor(readonly tag: string) {
    super();
  }

  append(...children: Element[]) { this.children.push(...children); }
  replaceChildren(...children: Element[]) { this.children = children; }
}

beforeEach(() => {
  vi.stubGlobal("document", { createElement: (tag: string) => new Element(tag) });
});
afterEach(() => vi.unstubAllGlobals());

const commands: ProjectCommand[] = [
  { step: "start", label: "起動", command: "npm start", ready: true, reason: null },
  { step: "run", label: "開発者モードで起動", command: "npm run dev", ready: true, reason: null },
  { step: "package", label: "インストーラーを作る", command: "npm run package", ready: false, reason: "まだ package.json がありません（ランで作られます）" },
];

it("shows a button per command, disables the ones that are not ready, and runs by step", () => {
  const slot = new Element("div");
  const onRun = vi.fn();
  renderProjectCommands(slot as unknown as HTMLElement, commands, onRun);
  const buttons = slot.children.filter((child) => child.tag === "button");
  expect(slot.children[0]?.textContent).toBe("作ったプログラム:");
  expect(buttons.map((button) => [button.textContent, button.disabled, button.title])).toEqual([
    ["起動", false, "ターミナルで npm start を動かします"],
    ["開発者モードで起動", false, "ターミナルで npm run dev を動かします"],
    ["インストーラーを作る", true, "まだ package.json がありません（ランで作られます）"],
  ]);
  buttons[1]?.dispatchEvent(new Event("click"));
  expect(onRun).toHaveBeenCalledWith("run");
  expect(projectCommandToast("npm run dev")).toBe("npm run dev をターミナルで動かしました");
});

it("shows nothing without commands and clears earlier buttons", () => {
  const slot = new Element("div");
  renderProjectCommands(slot as unknown as HTMLElement, commands, vi.fn());
  renderProjectCommands(slot as unknown as HTMLElement, [], vi.fn());
  expect(slot.children).toHaveLength(0);
});
