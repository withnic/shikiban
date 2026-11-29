import { clearAgentLimit } from "./api";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { clearLimitConfirmation, forgetAgentLimit } from "./limits";
import { formatError } from "./toast";

/** 「上限を解除」の確認。解除したら覚えている上限から外し、`onCleared` を呼ぶ。 */
export function confirmClearLimit(agent: string, name: string, onCleared: () => void = () => {}): void {
  const dialog = openDialog("上限を解除");
  const message = dialogText("pre", "");
  message.setAttribute("role", "alert");
  const cancel = dialogButton("やめる", () => dialog.close());
  const clear = dialogButton("上限を解除", () => {
    clear.disabled = true;
    cancel.disabled = true;
    message.textContent = "";
    clearAgentLimit(agent).then(() => {
      forgetAgentLimit(agent);
      dialog.close();
      onCleared();
    }).catch((err: unknown) => {
      message.textContent = formatError(err).text;
      clear.disabled = false;
      cancel.disabled = false;
    });
  }, true);
  const footer = document.createElement("footer");
  footer.append(cancel, clear);
  dialog.append(dialogText("h2", "上限を解除"), dialogText("p", clearLimitConfirmation(name)), message, footer);
}

export function clearLimitButton(agent: string, name: string, onCleared?: () => void): HTMLButtonElement {
  const button = dialogButton("上限を解除", () => confirmClearLimit(agent, name, onCleared));
  button.className += " limit-clear";
  return button;
}
