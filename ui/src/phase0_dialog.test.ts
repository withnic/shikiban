import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { addPhase0References, pickReferenceFiles } from "./api";
import { mergeReferencePaths, PHASE0_REFERENCES_NOTE, referenceFileName, showPhase0Dialog } from "./phase0_dialog";

vi.mock(import("./api"), async (importOriginal) => ({
  ...await importOriginal(), addPhase0References: vi.fn(), pickReferenceFiles: vi.fn(),
}));

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  open = false;
  textContent = "";
  type = "";
  className = "";

  constructor(readonly tag: string) {
    super();
  }

  append(...children: Element[]) { this.children.push(...children); }
  replaceChildren(...children: Element[]) { this.children = children; this.textContent = ""; }
  get text(): string { return this.textContent + this.children.map((child) => child.text).join(" "); }
  setAttribute() { /* Attributes have no effect in these tests. */ }
  remove() { this.open = false; }
  showModal() { this.open = true; }
  close() { this.open = false; this.dispatchEvent(new Event("close")); }

  querySelectorAll(tag: string): Element[] {
    return this.children.flatMap((child) => [
      ...(child.tag === tag ? [child] : []), ...child.querySelectorAll(tag),
    ]);
  }
}

let body: Element;
const dialog = () => body.children.at(-1)!;
const settle = async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); };
const buttons = (label: string) => dialog().querySelectorAll("button").filter((node) => node.textContent === label);
function click(label: string, index = 0) {
  const button = buttons(label)[index];
  expect(button?.disabled).toBe(false);
  button?.dispatchEvent(new Event("click"));
}
const rows = () => dialog().querySelectorAll("li").map((row) => row.text);

beforeEach(() => {
  vi.resetAllMocks();
  body = new Element("body");
  vi.stubGlobal("document", {
    body,
    createElement: (tag: string) => new Element(tag),
    createTextNode: (text: string) => Object.assign(new Element("#text"), { textContent: text }),
  });
});
afterEach(() => vi.unstubAllGlobals());

it("merges picked files once, ignoring case and separators, and shows file names", () => {
  expect(mergeReferencePaths(["C:\\Docs\\要件.md"], ["c:/docs/要件.md", "C:\\Docs\\画面.png", "C:\\Docs\\画面.png"]))
    .toEqual(["C:\\Docs\\要件.md", "C:\\Docs\\画面.png"]);
  expect(referenceFileName("C:\\Docs\\要件.md")).toBe("要件.md");
  expect(referenceFileName("C:/Docs/画面.png")).toBe("画面.png");
});

it("starts without references and copies nothing", async () => {
  const start = vi.fn().mockResolvedValue(undefined);
  showPhase0Dialog("C:\\work\\demo", start);
  expect(dialog().text).toContain(PHASE0_REFERENCES_NOTE);
  click("始める");
  await settle();
  expect(addPhase0References).not.toHaveBeenCalled();
  expect(start).toHaveBeenCalledOnce();
  expect(dialog().open).toBe(false);
});

it("copies the picked references before starting, and a removed one is not copied", async () => {
  vi.mocked(pickReferenceFiles)
    .mockResolvedValueOnce(["C:\\Docs\\要件.md", "C:\\Docs\\画面.png"])
    .mockResolvedValueOnce(["c:\\docs\\要件.md"]);
  vi.mocked(addPhase0References).mockResolvedValue(["docs/references/要件.md"]);
  const start = vi.fn().mockResolvedValue(undefined);
  showPhase0Dialog("C:\\work\\demo", start);
  click("ファイルを選ぶ…");
  await settle();
  click("ファイルを選ぶ…");
  await settle();
  expect(rows()).toHaveLength(2);
  expect(rows()[0]).toContain("要件.md");
  click("外す", 1);
  expect(rows()).toHaveLength(1);
  click("始める");
  await settle();
  expect(addPhase0References).toHaveBeenCalledWith("C:\\work\\demo", ["C:\\Docs\\要件.md"]);
  expect(start).toHaveBeenCalledOnce();
  expect(vi.mocked(addPhase0References).mock.invocationCallOrder[0]!)
    .toBeLessThan(start.mock.invocationCallOrder[0]!);
});

it("does not start the agent when the copy fails", async () => {
  vi.mocked(pickReferenceFiles).mockResolvedValue(["C:\\Docs\\large.bin"]);
  vi.mocked(addPhase0References).mockRejectedValue(new Error("50 MB を超える資料は添えられません: large.bin"));
  const start = vi.fn();
  showPhase0Dialog("C:\\work\\demo", start);
  click("ファイルを選ぶ…");
  await settle();
  click("始める");
  await settle();
  expect(start).not.toHaveBeenCalled();
  expect(dialog().open).toBe(true);
  expect(dialog().text).toContain("50 MB を超える資料");
  expect(buttons("始める")[0]?.disabled).toBe(false);
});
