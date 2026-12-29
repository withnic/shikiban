import { describe, expect, it } from "vitest";
import markdownSource from "./markdown.ts?raw";
import { renderMarkdown } from "./markdown";

interface FakeNode {
  kind: "fragment" | "element" | "text";
  tag?: string;
  text: string;
  className: string;
  type: string;
  disabled: boolean;
  checked: boolean;
  style: Record<string, string>;
  attrs: Record<string, string>;
  children: FakeNode[];
  appendChild(child: FakeNode): FakeNode;
  setAttribute(name: string, value: string): void;
  textContent: string;
}

function createFakeDocument(): Document {
  const makeNode = (kind: FakeNode["kind"], tag?: string, initialText = ""): FakeNode => {
    const node: FakeNode = {
      kind,
      tag,
      text: initialText,
      className: "",
      type: "",
      disabled: false,
      checked: false,
      style: {},
      attrs: {},
      children: [],
      appendChild(child: FakeNode) {
        this.children.push(child);
        return child;
      },
      setAttribute(name: string, value: string) {
        this.attrs[name] = value;
      },
      get textContent(): string {
        if (this.kind === "text") return this.text;
        if (this.children.length === 0) return this.text;
        return this.children.map((c) => c.textContent).join("");
      },
      set textContent(val: string) {
        this.text = val;
        this.children = [];
      },
    };
    return node;
  };

  return {
    createDocumentFragment: () => makeNode("fragment"),
    createElement: (tag: string) => makeNode("element", tag.toLowerCase()),
    createTextNode: (text: string) => makeNode("text", undefined, text),
  } as unknown as Document;
}

function collectElements(root: FakeNode): FakeNode[] {
  const out: FakeNode[] = [];
  const walk = (node: FakeNode) => {
    if (node.kind === "element") out.push(node);
    for (const child of node.children) walk(child);
  };
  walk(root);
  return out;
}

function collectText(root: FakeNode): string {
  return root.textContent;
}

describe("renderMarkdown", () => {
  it("renders headings, paragraphs, lists, checkboxes, tables, code, blockquotes, and emphasis", () => {
    const md = [
      "# Title",
      "",
      "Paragraph with **bold**, *italic*, ~~strike~~, and `code()`.",
      "",
      "- [x] done task",
      "- [ ] open task",
      "",
      "3. third item",
      "",
      "> quoted line",
      "",
      "| Col A | Col B |",
      "| :--- | ---: |",
      "| left | right |",
      "",
      "```ts",
      "const x = 1 < 2;",
      "```",
    ].join("\n");

    const doc = createFakeDocument();
    const frag = renderMarkdown(md, doc) as unknown as FakeNode;
    const elements = collectElements(frag);
    const tags = elements.map((el) => el.tag);

    expect(tags).toContain("h1");
    expect(tags).toContain("p");
    expect(tags).toContain("strong");
    expect(tags).toContain("em");
    expect(tags).toContain("del");
    expect(tags).toContain("code");
    expect(tags).toContain("ul");
    expect(tags).toContain("ol");
    expect(tags).toContain("blockquote");
    expect(tags).toContain("table");
    expect(tags).toContain("thead");
    expect(tags).toContain("tbody");
    expect(tags).toContain("pre");

    const checkboxes = elements.filter((el) => el.tag === "input" && el.type === "checkbox");
    expect(checkboxes).toHaveLength(2);
    expect(checkboxes[0]!.checked).toBe(true);
    expect(checkboxes[0]!.disabled).toBe(true);
    expect(checkboxes[1]!.checked).toBe(false);
    expect(checkboxes[1]!.disabled).toBe(true);

    const ol = elements.find((el) => el.tag === "ol");
    expect(ol?.attrs["start"]).toBe("3");

    const headers = elements.filter((el) => el.tag === "th");
    expect(headers.map((h) => h.style["textAlign"])).toEqual(["left", "right"]);

    const codeBlock = elements.find((el) => el.tag === "pre")?.children[0];
    expect(codeBlock?.textContent).toBe("const x = 1 < 2;");
  });

  it("renders script, img onerror, and javascript links as plain text with no unsafe elements or attributes", () => {
    const md = [
      "<script>alert(1)</script>",
      "",
      'Inline <img src=x onerror="alert(1)"> here.',
      "",
      "[click me](javascript:alert(1))",
      "",
      "<javascript:alert(2)>",
      "",
      "![alt text](https://example.com/a.png)",
    ].join("\n");

    const doc = createFakeDocument();
    const frag = renderMarkdown(md, doc) as unknown as FakeNode;
    const elements = collectElements(frag);

    expect(elements.some((el) => el.tag === "script")).toBe(false);
    expect(elements.some((el) => el.tag === "img")).toBe(false);
    expect(elements.some((el) => el.tag === "a")).toBe(false);
    for (const el of elements) {
      expect(el.attrs["onerror"]).toBeUndefined();
      expect(el.attrs["href"]).toBeUndefined();
      expect(el.attrs["src"]).toBeUndefined();
    }

    const text = collectText(frag);
    expect(text).toContain("<script>alert(1)</script>");
    expect(text).toContain('<img src=x onerror="alert(1)">');
    expect(text).toContain("click me");
    expect(text).toContain("alt text");
  });

  it("never uses innerHTML, outerHTML, or insertAdjacentHTML in markdown.ts", () => {
    expect(markdownSource).not.toMatch(/\binnerHTML\b|\bouterHTML\b|\binsertAdjacentHTML\b/);
  });
});
