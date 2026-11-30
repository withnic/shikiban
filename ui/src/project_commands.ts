import type { ProjectCommand, ProjectCommandStep } from "./api";

/** 作ったプログラムの起動・インストーラーの作成のボタン（016 §3.3）。コマンドがなければ空にする。 */
export function renderProjectCommands(
  slot: HTMLElement,
  commands: readonly ProjectCommand[],
  onRun: (step: ProjectCommandStep) => void,
): void {
  slot.replaceChildren();
  if (commands.length === 0) return;
  const label = document.createElement("span");
  label.className = "action-label";
  label.textContent = "作ったプログラム:";
  slot.append(label);
  for (const command of commands) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "btn";
    button.textContent = command.label;
    button.disabled = !command.ready;
    button.title = command.ready ? `ターミナルで ${command.command} を動かします` : (command.reason ?? command.command);
    button.addEventListener("click", () => onRun(command.step));
    slot.append(button);
  }
}

export function projectCommandToast(name: string): string {
  return `${name} をターミナルで動かしました`;
}
