import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ProjectCommand, ProjectInstaller } from "./api";
import {
  formatInstallerTime,
  installerButtonTitle,
  installerOpenedToast,
  NO_INSTALLER_REASON,
  projectCommandToast,
  renderProjectCommands,
} from "./project_commands";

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

it("shows the open installer folder button beside package and toggles state by installer", () => {
  const slot = new Element("div");
  const onOpen = vi.fn();
  renderProjectCommands(slot as unknown as HTMLElement, commands, vi.fn(), null, onOpen);
  let buttons = slot.children.filter((child) => child.tag === "button");
  expect(buttons.map((button) => [button.textContent, button.disabled, button.title])).toEqual([
    ["起動", false, "ターミナルで npm start を動かします"],
    ["開発者モードで起動", false, "ターミナルで npm run dev を動かします"],
    ["インストーラーを作る", true, "まだ package.json がありません（ランで作られます）"],
    ["フォルダーで開く", true, NO_INSTALLER_REASON],
  ]);

  const modifiedMs = new Date(2026, 11, 1, 20, 15).getTime();
  const installer: ProjectInstaller = { name: "my-app Setup 1.0.0.exe", modified_ms: modifiedMs };
  renderProjectCommands(slot as unknown as HTMLElement, commands, vi.fn(), installer, onOpen);
  buttons = slot.children.filter((child) => child.tag === "button");
  expect(buttons[3]?.disabled).toBe(false);
  expect(buttons[3]?.title).toBe("my-app Setup 1.0.0.exe（2026/12/01 20:15）をエクスプローラーで開きます");
  buttons[3]?.dispatchEvent(new Event("click"));
  expect(onOpen).toHaveBeenCalledTimes(1);

  expect(formatInstallerTime(modifiedMs)).toBe("2026/12/01 20:15");
  expect(installerButtonTitle({ name: "app.msi", modified_ms: null })).toBe("app.msi をエクスプローラーで開きます");
  expect(installerOpenedToast("my-app Setup 1.0.0.exe")).toBe("my-app Setup 1.0.0.exe をフォルダーで開きました");
});

it("omits the open installer folder button when there is no package command", () => {
  const slot = new Element("div");
  const onlyRun: ProjectCommand[] = [
    { step: "run", label: "起動", command: "cargo run", ready: true, reason: null },
  ];
  renderProjectCommands(
    slot as unknown as HTMLElement,
    onlyRun,
    vi.fn(),
    { name: "ignored.exe", modified_ms: 1 },
    vi.fn(),
  );
  const buttons = slot.children.filter((child) => child.tag === "button");
  expect(buttons.map((button) => button.textContent)).toEqual(["起動"]);
});

it("shows nothing without commands and clears earlier buttons", () => {
  const slot = new Element("div");
  renderProjectCommands(slot as unknown as HTMLElement, commands, vi.fn());
  renderProjectCommands(slot as unknown as HTMLElement, [], vi.fn());
  expect(slot.children).toHaveLength(0);
});
