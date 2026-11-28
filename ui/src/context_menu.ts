import type { AgentDef } from "./api";

export interface ContextMenuItem {
  agentId: string;
  agentName: string;
  label: string;
  targetDir: string;
}

export interface MenuPosition {
  left: number;
  top: number;
}

/**
 * フォルダー右クリックメニューの項目一覧を組み立てる。
 * 有効なエージェントの数だけ「<エージェント名> をここで起動」を生成する。
 */
export function buildFolderContextMenuItems(
  agents: readonly AgentDef[],
  targetDir: string,
): ContextMenuItem[] {
  return agents
    .filter((agent) => agent.enabled)
    .map((agent) => ({
      agentId: agent.id,
      agentName: agent.name,
      label: `${agent.name} をここで起動`,
      targetDir,
    }));
}

/**
 * メニューがビューポートからはみ出さないように座標を調整する。
 */
export function clampMenuPosition(
  x: number,
  y: number,
  menuWidth: number,
  menuHeight: number,
  viewportWidth: number,
  viewportHeight: number,
  margin = 8,
): MenuPosition {
  const maxLeft = Math.max(margin, viewportWidth - menuWidth - margin);
  const maxTop = Math.max(margin, viewportHeight - menuHeight - margin);

  const left = Math.min(Math.max(margin, x), maxLeft);
  const top = Math.min(Math.max(margin, y), maxTop);
  return { left, top };
}

export class ContextMenuController {
  private menuEl: HTMLDivElement | null = null;
  private cleanupFns: Array<() => void> = [];

  open(
    x: number,
    y: number,
    items: readonly ContextMenuItem[],
    onSelect: (item: ContextMenuItem) => void,
  ): void {
    this.close();

    const menu = document.createElement("div");
    menu.className = "context-menu";
    menu.setAttribute("role", "menu");
    menu.style.visibility = "hidden";
    menu.style.left = "0px";
    menu.style.top = "0px";

    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "context-menu-empty";
      empty.textContent = "有効なエージェントがありません";
      menu.appendChild(empty);
    } else {
      for (const item of items) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "context-menu-item";
        btn.setAttribute("role", "menuitem");
        btn.textContent = item.label;
        btn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          this.close();
          onSelect(item);
        });
        menu.appendChild(btn);
      }
    }

    document.body.appendChild(menu);
    this.menuEl = menu;

    const rect = menu.getBoundingClientRect();
    const pos = clampMenuPosition(
      x,
      y,
      rect.width,
      rect.height,
      window.innerWidth,
      window.innerHeight,
    );
    menu.style.left = `${pos.left}px`;
    menu.style.top = `${pos.top}px`;
    menu.style.visibility = "visible";

    const onKeyDown = (ev: KeyboardEvent): void => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        this.close();
      }
    };
    const onMouseDown = (ev: MouseEvent): void => {
      if (this.menuEl !== null && ev.target instanceof Node && !this.menuEl.contains(ev.target)) {
        this.close();
      }
    };
    const onDismiss = (): void => {
      this.close();
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("scroll", onDismiss, true);
    window.addEventListener("resize", onDismiss);
    window.addEventListener("blur", onDismiss);

    this.cleanupFns = [
      () => document.removeEventListener("keydown", onKeyDown),
      () => document.removeEventListener("mousedown", onMouseDown),
      () => document.removeEventListener("scroll", onDismiss, true),
      () => window.removeEventListener("resize", onDismiss),
      () => window.removeEventListener("blur", onDismiss),
    ];
  }

  close(): void {
    for (const fn of this.cleanupFns) {
      fn();
    }
    this.cleanupFns = [];
    if (this.menuEl !== null) {
      this.menuEl.remove();
      this.menuEl = null;
    }
  }
}
