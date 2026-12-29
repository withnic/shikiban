import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { SetupCheckReport } from "./api";
import { renderSidebarVersions, renderVersionDetails } from "./versions";

class Element {
  children: Element[] = [];
  textContent = "";
  hidden = false;
  className = "";
  private classes = new Set<string>();
  classList = {
    toggle: (name: string, on: boolean) => { if (on) this.classes.add(name); else this.classes.delete(name); },
    contains: (name: string) => this.classes.has(name),
  };

  constructor(readonly tag: string) {}
  append(...children: Element[]) { this.children.push(...children); }
  get text(): string { return [this.textContent, ...this.children.map((child) => child.text)].filter(Boolean).join(" "); }
}

const setup = (overrides: Partial<SetupCheckReport>, reifu?: { status: string; path?: string }): SetupCheckReport => ({
  items: reifu ? [{ id: "reifu", status: reifu.status, path: reifu.path ?? null }] : [],
  has_missing_required: false,
  has_enabled_agent: true,
  ...overrides,
} as unknown as SetupCheckReport);

let appVersion: Element;
let reifuVersion: Element;
let doc: { title: string };

beforeEach(() => {
  appVersion = new Element("small");
  reifuVersion = new Element("small");
  doc = { title: "shikiban" };
  vi.stubGlobal("document", Object.assign(doc, {
    createElement: (tag: string) => new Element(tag),
    getElementById: (id: string) => ({ "shikiban-version": appVersion, "reifu-version": reifuVersion })[id] ?? null,
  }));
});
afterEach(() => vi.unstubAllGlobals());

it("shows the shikiban version in the sidebar and the window title", () => {
  renderSidebarVersions("0.1.4", undefined);
  expect(appVersion.textContent).toBe("v0.1.4");
  expect(doc.title).toBe("shikiban v0.1.4");
  // セットアップの確認の前は reifu の行を出さない。
  expect(reifuVersion.hidden).toBe(true);
  expect(reifuVersion.textContent).toBe("");
});

it.each([
  ["current", setup({ reifu_version: "0.21.0" }), "reifu v0.21.0", false],
  ["update required", setup({ reifu_version: "0.19.0", reifu_update_required: true }), "reifu v0.19.0（更新が必要）", true],
  ["missing", setup({}, { status: "missing" }), "reifu 未導入", false],
  ["unreadable", setup({}, { status: "installed" }), "", false],
] as const)("labels reifu when %s", (_name, report, label, warning) => {
  renderSidebarVersions("0.1.4", report);
  expect(reifuVersion.textContent).toBe(label);
  expect(reifuVersion.hidden).toBe(label === "");
  expect(reifuVersion.classList.contains("version-warning")).toBe(warning);
});

it("lists both versions and the reifu path in selectable settings text", () => {
  const section = renderVersionDetails({
    shikiban: "0.1.4",
    setup: setup({ reifu_version: "0.21.0" }, { status: "installed", path: "C:\\Tools\\reifu.exe" }),
  }) as unknown as Element;
  expect(section.className).toBe("version-details");
  expect(section.text).toContain("バージョン");
  expect(section.text).toContain("shikiban v0.1.4");
  expect(section.text).toContain("reifu v0.21.0");
  expect(section.text).toContain("C:\\Tools\\reifu.exe");
});
