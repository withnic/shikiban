import type { ProjectIcon } from "./api";

export const ICON_REPLACED = "アイコンを差し替えました。次の起動とインストーラーから変わります";

/** 「アイコン」の表示（017 §3.1）。`state` が null（ts-electron でない）なら空にする。 */
export function renderAppIcon(
  slot: HTMLElement,
  state: ProjectIcon | null,
  busy: boolean,
  onPick: () => void,
): void {
  slot.replaceChildren();
  if (state === null) return;
  const label = document.createElement("span");
  label.className = "action-label";
  label.textContent = "アイコン:";
  slot.append(label);
  if (state.icon !== null) {
    const image = document.createElement("img");
    image.className = "app-icon-preview";
    image.src = state.icon.data_url;
    image.width = 48;
    image.height = 48;
    image.alt = "アプリのアイコン";
    const size = document.createElement("span");
    size.className = "app-icon-size";
    size.textContent = `${state.icon.width}×${state.icon.height}`;
    slot.append(image, size);
  } else {
    const hint = document.createElement("span");
    hint.className = "action-hint";
    hint.textContent = state.problem ?? "まだありません（Electron の既定のアイコン）";
    slot.append(hint);
  }
  const button = document.createElement("button");
  button.type = "button";
  button.className = "btn";
  button.textContent = "画像を選ぶ…";
  button.title = "256×256 から 4096×4096 の正方形の PNG（10 MB まで）を build/icon.png に置き換えます";
  button.disabled = busy;
  button.addEventListener("click", onPick);
  slot.append(button);
}
