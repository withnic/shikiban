import type { ProjectCommand, ProjectCommandStep, ProjectInstaller } from "./api";

export const NO_INSTALLER_REASON = "まだインストーラーがありません（「インストーラーを作る」で作れます）";

/** 更新日時（Unix ミリ秒）をローカル時刻の `YYYY/MM/DD HH:MM` に整形する。 */
export function formatInstallerTime(modifiedMs: number): string {
  const date = new Date(modifiedMs);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}/${pad(date.getMonth() + 1)}/${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function installerButtonTitle(installer: ProjectInstaller | null): string {
  if (installer === null) return NO_INSTALLER_REASON;
  if (installer.modified_ms === null) return `${installer.name} をエクスプローラーで開きます`;
  return `${installer.name}（${formatInstallerTime(installer.modified_ms)}）をエクスプローラーで開きます`;
}

export function installerOpenedToast(name: string): string {
  return `${name} をフォルダーで開きました`;
}

/**
 * 作ったプログラムの起動・インストーラーの作成・フォルダーで開くボタン（016 §3.3、021 §3.3）。
 * コマンドがなければ空にする。
 */
export function renderProjectCommands(
  slot: HTMLElement,
  commands: readonly ProjectCommand[],
  onRun: (step: ProjectCommandStep) => void,
  installer: ProjectInstaller | null = null,
  onOpenInstaller?: () => void,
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
    if (command.step === "package" && onOpenInstaller !== undefined) {
      const openButton = document.createElement("button");
      openButton.type = "button";
      openButton.className = "btn";
      openButton.textContent = "フォルダーで開く";
      openButton.disabled = installer === null;
      openButton.title = installerButtonTitle(installer);
      openButton.addEventListener("click", () => onOpenInstaller());
      slot.append(openButton);
    }
  }
}

export function projectCommandToast(name: string): string {
  return `${name} をターミナルで動かしました`;
}
