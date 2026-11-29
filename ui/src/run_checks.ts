import { investigateRun, scanUnpushed, startRun, type RunOptions, type RunUpdate, type Stage, type ScanReport, type SecretScanFailure } from "./api";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";


export function canInvestigate(stage: Stage | undefined, result: RunUpdate["progress"]["result"] | undefined): boolean {
  return stage === "blocked" || result === "blocked" || result === "failed";
}

export async function startWithNetworkCheck(project: string, options: RunOptions): Promise<boolean> {
  if (await startRun(project, options) === "started") return true;
  const choice = await confirmRunNetwork();
  if (choice === null) return false;
  return (await startRun(project, options, choice)) === "started";
}

export function confirmRunNetwork(): Promise<"enable" | "keep_disabled" | null> {
  return new Promise((resolve) => {
    const dialog = openDialog("ネットワークの確認");
    const choose = (choice: "enable" | "keep_disabled" | null) => {
      resolve(choice);
      dialog.close();
    };
    dialog.addEventListener("close", () => resolve(null), { once: true });
    const footer = document.createElement("footer");
    footer.append(
      dialogButton("やめる", () => choose(null)),
      dialogButton("このまま始める", () => choose("keep_disabled")),
      dialogButton("許して始める", () => choose("enable"), true),
    );
    dialog.append(
      dialogText("h2", "ネットワークの確認"),
      dialogText("p", "このプロジェクトでは、エージェントがネットワークに出られません（sandbox.network_access: false）。npm・cargo・go などで依存をダウンロードできず、止まることがあります。ネットワークを許しますか？"),
      dialogText("p", "危ない操作（git push・rm -rf など）は、.reifu.jsonc の deny_commands と sandbox で止めたままです。"),
      dialogText("p", "「許して始める」を選ぶと設定を変更し、未コミットの変更を許可して始めます。"),
      footer,
    );
  });
}

export function renderScanResult(container: HTMLElement, scan: ScanReport, unpushed: boolean): void {
  if (scan.findings.length === 0) {
    container.replaceChildren(dialogText("p", unpushed
      ? "見つかりませんでした（" + (scan.range ?? "—") + "、" + scan.commits + " 件のコミット）"
      : "見つかりませんでした"));
    return;
  }
  const table = document.createElement("table");
  table.className = "scan-table";
  const heading = table.createTHead().insertRow();
  for (const label of ["ファイル", "行", "コミット", "ルール", "伏せた値", "重さ"]) {
    heading.append(dialogText("th", label));
  }
  const body = table.createTBody();
  for (const finding of scan.findings) {
    const row = body.insertRow();
    for (const value of [finding.path, finding.line, finding.commit, finding.rule, finding.masked, finding.severity]) {
      row.insertCell().textContent = String(value ?? "—");
    }
  }
  container.replaceChildren(table);
  if (unpushed) {
    container.append(dialogText("p", "見つかったものは、コミットをやり直さないと履歴に残ります。push する前に直してください"));
  }
}

export function showPublishCheck(project: string): void {
  const dialog = openDialog("公開前のチェック");
  const body = dialogText("div", "確認中…");
  body.setAttribute("aria-live", "polite");
  const footer = document.createElement("footer");
  footer.append(dialogButton("閉じる", () => dialog.close()));
  dialog.append(dialogText("h2", "公開前のチェック"), body, footer);
  void scanUnpushed(project).then((scan) => renderScanResult(body, scan, true)).catch((err: unknown) => {
    body.replaceChildren(dialogText("pre", formatError(err).text));
  });
}

export function showInvestigation(
  project: string,
  secretScan: SecretScanFailure | null | undefined,
  launch: (() => Promise<void>) | null,
  onStarted: () => void,
): void {
  const dialog = openDialog("原因を調べる");
  const body = dialogText("div", "確認中…");
  const message = dialogText("pre", "");
  message.setAttribute("role", "alert");
  const footer = document.createElement("footer");
  footer.append(dialogButton("閉じる", () => dialog.close()));
  dialog.append(dialogText("h2", "原因を調べる"), body, message, footer);

  const runAction = async (action: () => Promise<void>) => {
    const buttons = [...footer.querySelectorAll("button")].filter((button) => !button.disabled);
    buttons.forEach((button) => { button.disabled = true; });
    const preventCancel = (event: Event) => event.preventDefault();
    dialog.addEventListener("cancel", preventCancel);
    message.textContent = "";
    try {
      await action();
      dialog.close();
    } catch (err) {
      message.textContent = formatError(err).text;
    } finally {
      buttons.forEach((button) => { button.disabled = false; });
      dialog.removeEventListener("cancel", preventCancel);
    }
  };

  void investigateRun(project, secretScan).then((result) => {
    if (!dialog.open) return;
    body.replaceChildren();
    const phase = result.cause === "network" ? result.recovery.phase : result.phase;
    if (phase) body.append(dialogText("p", phase));
    const agent = dialogButton("エージェントに調べさせる", () => {
      if (launch !== null) void runAction(launch);
    });
    agent.disabled = launch === null;
    if (launch === null) body.append(dialogText("p", "最初の指示（prompt_args）に対応するエージェントを選んでください。"));
    footer.append(agent);
    switch (result.cause) {
      case "network": {
        const report = result.recovery.report;
        body.append(dialogText("p", "ネットワークが許されていないのが原因の可能性が高いです。"));
        if (report !== null) {
          body.append(dialogText("h3", "BLOCKED_REPORT.md"), dialogText("pre", report));
          body.append(dialogText("p", "「ネットワークを許して続ける」を押すと、表示した報告書を削除します。"));
        }
        body.append(dialogText("p", "設定を変更し、未コミットの変更を許可して、同じフェーズから再開します。"));
        footer.append(dialogButton("ネットワークを許して続ける", () => {
          void runAction(async () => {
            await startRun(project, undefined, undefined, result.recovery);
            onStarted();
          });
        }, true));
        break;
      }
      case "secrets": {
        body.append(dialogText("p", "秘密情報か個人情報が見つかったので、コミットしていません。"));
        const findings = document.createElement("div");
        renderScanResult(findings, result.scan, false);
        body.append(findings, dialogText("p", "見つかった箇所を直したら「再開」で続けてください。"));
        break;
      }
      case "unknown":
        if (result.report !== null) body.append(dialogText("pre", result.report));
        if (launch !== null) void runAction(launch);
        break;
    }
  }).catch((err: unknown) => {
    body.replaceChildren(dialogText("pre", formatError(err).text));
  });
}
