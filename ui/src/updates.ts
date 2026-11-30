import type { UpdateNotice, UpdateNotices, UpdateProduct } from "./api";
import { dialogButton, dialogText } from "./dialog";

// Why the update button of `product` is disabled ("" when it can be pressed). While one
// product updates, only its own notice says 更新中…; the other waits for it to finish.
export function updateBlockReason(
  running: boolean, installing: boolean, updating: UpdateProduct | null, product: UpdateProduct,
): string {
  if (running) return "ランが終わってから更新できます";
  if (installing) return "導入が終わってから更新できます";
  if (updating === null) return "";
  return updating === product ? "更新中…" : `${updating} の更新が終わってから更新できます`;
}

export function updateMessage(product: UpdateProduct, notice: UpdateNotice): string {
  return notice.required
    ? `更新が必要（今 v${notice.current}、v${notice.version} 以上が必要）`
    : `${product} の新しい版 v${notice.version} があります（今 v${notice.current}）`;
}

export function updateButton(product: UpdateProduct, reason: string, apply: () => void): HTMLButtonElement {
  const button = dialogButton(product === "reifu" ? "更新する" : "更新して再起動", apply);
  button.disabled = reason !== "";
  return button;
}

export function renderUpdateNotices(
  container: HTMLElement,
  notices: UpdateNotices,
  reasonFor: (product: UpdateProduct) => string,
  apply: (product: UpdateProduct, version: string) => void,
  skip: (product: UpdateProduct, version: string) => void,
): void {
  container.replaceChildren();
  for (const product of ["reifu", "shikiban"] as const) {
    const notice = notices[product];
    if (!notice) continue;
    const banner = document.createElement("div");
    banner.className = "banner banner-warning setup-banner";
    const message = updateMessage(product, notice);
    const reason = reasonFor(product);
    banner.append(dialogText("span", notice.required ? `reifu の${message}` : message),
      updateButton(product, reason, () => apply(product, notice.version)));
    if (!notice.required) banner.append(dialogButton("今回は見送る", () => skip(product, notice.version)));
    if (reason) banner.append(dialogText("span", reason));
    container.append(banner);
  }
}
