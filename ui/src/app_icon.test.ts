import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { renderAppIcon } from "./app_icon";

class Element extends EventTarget {
  children: Element[] = [];
  disabled = false;
  textContent = "";
  title = "";
  type = "";
  className = "";
  src = "";
  alt = "";
  width = 0;
  height = 0;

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

const render = (state: Parameters<typeof renderAppIcon>[1], busy = false, onPick = vi.fn()) => {
  const slot = new Element("div");
  renderAppIcon(slot as unknown as HTMLElement, state, busy, onPick);
  return slot;
};

it("shows the current icon with its size and picks a new image", () => {
  const onPick = vi.fn();
  const slot = render({ icon: { data_url: "data:image/png;base64,AAAA", width: 512, height: 512 }, problem: null }, false, onPick);
  const [label, image, size, button] = slot.children;
  expect(label?.textContent).toBe("アイコン:");
  expect([image?.tag, image?.src, image?.width]).toEqual(["img", "data:image/png;base64,AAAA", 48]);
  expect(size?.textContent).toBe("512×512");
  expect(button?.textContent).toBe("画像を選ぶ…");
  button?.dispatchEvent(new Event("click"));
  expect(onPick).toHaveBeenCalledOnce();
});

it("explains a missing or bad icon, disables picking while busy, and hides for other presets", () => {
  expect(render({ icon: null, problem: null }).children[1]?.textContent).toBe("まだありません（Electron の既定のアイコン）");
  const bad = render({ icon: null, problem: "build/icon.png を使えません: 正方形の画像を選んでください（今は 640×480）" });
  expect(bad.children[1]?.textContent).toContain("正方形の画像");
  expect(bad.children.some((child) => child.tag === "img")).toBe(false);
  expect(render({ icon: null, problem: null }, true).children.at(-1)?.disabled).toBe(true);
  expect(render(null).children).toHaveLength(0);
});
