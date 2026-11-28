export function openDialog(title: string): HTMLDialogElement {
  const dialog = document.createElement("dialog");
  dialog.className = "workflow-dialog";
  dialog.setAttribute("aria-label", title);
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
  return dialog;
}

export function dialogButton(label: string, action: () => void, primary = false): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = primary ? "btn btn-primary" : "btn";
  button.textContent = label;
  button.addEventListener("click", action);
  return button;
}

export function dialogText<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text: string,
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  element.textContent = text;
  return element;
}

export function dialogField(label: string, field: HTMLElement): HTMLLabelElement {
  const element = dialogText("label", label);
  element.append(field);
  return element;
}
