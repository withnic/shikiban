import { marked, type Token, type Tokens } from "marked";

function appendInlineTokens(
  parent: Node,
  tokens: readonly Token[] | undefined,
  doc: Document,
): void {
  if (!tokens) return;
  for (const token of tokens) {
    appendInlineToken(parent, token, doc);
  }
}

function appendInlineToken(parent: Node, token: Token, doc: Document): void {
  switch (token.type) {
    case "text": {
      const textToken = token as Tokens.Text;
      if (textToken.tokens && textToken.tokens.length > 0) {
        appendInlineTokens(parent, textToken.tokens, doc);
      } else {
        parent.appendChild(doc.createTextNode(textToken.text));
      }
      return;
    }
    case "strong": {
      const el = doc.createElement("strong");
      appendInlineTokens(el, (token as Tokens.Strong).tokens, doc);
      parent.appendChild(el);
      return;
    }
    case "em": {
      const el = doc.createElement("em");
      appendInlineTokens(el, (token as Tokens.Em).tokens, doc);
      parent.appendChild(el);
      return;
    }
    case "del": {
      const el = doc.createElement("del");
      appendInlineTokens(el, (token as Tokens.Del).tokens, doc);
      parent.appendChild(el);
      return;
    }
    case "codespan": {
      const el = doc.createElement("code");
      el.className = "md-inline-code";
      el.textContent = (token as Tokens.Codespan).text;
      parent.appendChild(el);
      return;
    }
    case "br": {
      parent.appendChild(doc.createElement("br"));
      return;
    }
    case "escape": {
      parent.appendChild(doc.createTextNode((token as Tokens.Escape).text));
      return;
    }
    case "link": {
      // リンクは href 属性や <a> 要素を作らず、文字だけを出す（仕様 022 §3.5）。
      const linkToken = token as Tokens.Link;
      const el = doc.createElement("span");
      el.className = "md-link-text";
      if (linkToken.tokens && linkToken.tokens.length > 0) {
        appendInlineTokens(el, linkToken.tokens, doc);
      } else {
        el.textContent = linkToken.text;
      }
      parent.appendChild(el);
      return;
    }
    case "image": {
      // 画像は <img> 要素を作らず、代替の文字だけを出す（仕様 022 §3.5）。
      const imgToken = token as Tokens.Image;
      const el = doc.createElement("span");
      el.className = "md-image-alt";
      el.textContent = imgToken.text || imgToken.title || "";
      parent.appendChild(el);
      return;
    }
    case "html": {
      // 生の HTML は要素にせず、文字として出す（仕様 022 §3.5）。
      parent.appendChild(doc.createTextNode(token.raw));
      return;
    }
    case "checkbox": {
      return;
    }
    default: {
      if (token.raw) {
        parent.appendChild(doc.createTextNode(token.raw));
      }
    }
  }
}

function appendBlockTokens(
  parent: Node,
  tokens: readonly Token[] | undefined,
  doc: Document,
): void {
  if (!tokens) return;
  for (const token of tokens) {
    appendBlockToken(parent, token, doc);
  }
}

function appendListItem(parent: Node, item: Tokens.ListItem, doc: Document): void {
  const li = doc.createElement("li");
  if (item.task) {
    li.className = "md-task-item";
    const checkbox = doc.createElement("input");
    checkbox.type = "checkbox";
    checkbox.disabled = true;
    checkbox.checked = Boolean(item.checked);
    li.appendChild(checkbox);
  }
  appendBlockTokens(li, item.tokens, doc);
  parent.appendChild(li);
}

function appendTableCell(
  row: Node,
  cell: Tokens.TableCell,
  tagName: "th" | "td",
  doc: Document,
): void {
  const el = doc.createElement(tagName);
  if (cell.align === "left" || cell.align === "center" || cell.align === "right") {
    el.style.textAlign = cell.align;
  }
  appendInlineTokens(el, cell.tokens, doc);
  row.appendChild(el);
}

function appendBlockToken(parent: Node, token: Token, doc: Document): void {
  switch (token.type) {
    case "space":
    case "def":
    case "checkbox": {
      return;
    }
    case "heading": {
      const heading = token as Tokens.Heading;
      const depth = Math.min(6, Math.max(1, heading.depth));
      const el = doc.createElement(`h${depth}`);
      appendInlineTokens(el, heading.tokens, doc);
      parent.appendChild(el);
      return;
    }
    case "paragraph": {
      const p = doc.createElement("p");
      appendInlineTokens(p, (token as Tokens.Paragraph).tokens, doc);
      parent.appendChild(p);
      return;
    }
    case "list": {
      const list = token as Tokens.List;
      const el = doc.createElement(list.ordered ? "ol" : "ul");
      if (list.ordered && typeof list.start === "number" && list.start !== 1) {
        el.setAttribute("start", String(list.start));
      }
      for (const item of list.items) {
        appendListItem(el, item, doc);
      }
      parent.appendChild(el);
      return;
    }
    case "table": {
      const tableToken = token as Tokens.Table;
      const table = doc.createElement("table");
      table.className = "md-table";

      const thead = doc.createElement("thead");
      const headRow = doc.createElement("tr");
      for (const cell of tableToken.header) {
        appendTableCell(headRow, cell, "th", doc);
      }
      thead.appendChild(headRow);
      table.appendChild(thead);

      if (tableToken.rows.length > 0) {
        const tbody = doc.createElement("tbody");
        for (const rowCells of tableToken.rows) {
          const tr = doc.createElement("tr");
          for (const cell of rowCells) {
            appendTableCell(tr, cell, "td", doc);
          }
          tbody.appendChild(tr);
        }
        table.appendChild(tbody);
      }

      parent.appendChild(table);
      return;
    }
    case "code": {
      const pre = doc.createElement("pre");
      pre.className = "md-code";
      const code = doc.createElement("code");
      code.textContent = (token as Tokens.Code).text;
      pre.appendChild(code);
      parent.appendChild(pre);
      return;
    }
    case "blockquote": {
      const quote = doc.createElement("blockquote");
      appendBlockTokens(quote, (token as Tokens.Blockquote).tokens, doc);
      parent.appendChild(quote);
      return;
    }
    case "hr": {
      parent.appendChild(doc.createElement("hr"));
      return;
    }
    case "html": {
      // 生の HTML ブロックは要素にせず、文字として出す（仕様 022 §3.5）。
      const p = doc.createElement("p");
      p.className = "md-raw-html";
      p.textContent = token.raw;
      parent.appendChild(p);
      return;
    }
    case "text": {
      const textToken = token as Tokens.Text;
      if (textToken.tokens && textToken.tokens.length > 0) {
        appendInlineTokens(parent, textToken.tokens, doc);
      } else {
        parent.appendChild(doc.createTextNode(textToken.text));
      }
      return;
    }
    default: {
      if (token.raw) {
        parent.appendChild(doc.createTextNode(token.raw));
      }
    }
  }
}

/**
 * marked の字句解析の結果から DOM を組み立てる。
 * HTML 文字列を解釈せず、文字はすべて `textContent` / `createTextNode` で入れる。
 */
export function renderMarkdown(source: string, doc: Document = document): DocumentFragment {
  const fragment = doc.createDocumentFragment();
  const tokens = marked.lexer(source, { gfm: true });
  appendBlockTokens(fragment, tokens, doc);
  return fragment;
}

export function renderMarkdownInto(container: HTMLElement, source: string): void {
  const doc = container.ownerDocument ?? document;
  container.replaceChildren(renderMarkdown(source, doc));
}
