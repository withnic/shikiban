import { agentTrustStatus, codexTrustStatus, trustAgents, trustCodex, investigateRun, scanUnpushed, startRun, type RunOptions, type RunUpdate, type Stage, type ScanReport, type SecretScanFailure } from "./api";
import { dialogButton, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";
import { normalizePathKey } from "./projects";
import { describeLimit } from "./limits";
import { clearLimitButton } from "./limit_actions";


export function canInvestigate(stage: Stage | undefined, result: RunUpdate["progress"]["result"] | undefined): boolean {
  return stage === "blocked" || result === "blocked" || result === "failed" || result === "timed_out";
}

/** GUI から選べる制限時間（分）。core の TIMEOUT_CHOICES と同じ。 */
export const TIMEOUT_CHOICES = [60, 90, 120] as const;

/** Go の時間（"30m0s"・"1h30m0s"）を分にする。読めなければ null。 */
export function durationMinutes(text: string | null): number | null {
  if (text === null) return null;
  const match = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+(?:\.\d+)?)s)?$/.exec(text);
  if (match === null || text === "") return null;
  const [, h = "0", m = "0", s = "0"] = match;
  return Number(h) * 60 + Number(m) + Number(s) / 60;
}

export function timeoutLabel(minutes: number): string {
  return minutes >= 120 && minutes % 60 === 0 ? `${minutes / 60} 時間` : `${minutes} 分`;
}

/** 時間切れから再開するときの選択肢。今の制限時間以下は出さない。 */
export function longerTimeouts(timeout: string | null): number[] {
  const current = durationMinutes(timeout) ?? 0;
  return TIMEOUT_CHOICES.filter((minutes) => minutes > current);
}

export async function startWithNetworkCheck(project: string, options: RunOptions): Promise<boolean> {
  let network: "enable" | "keep_disabled" | undefined;
  let result = await startRun(project, options);
  if (result === "confirm_network") {
    const choice = await confirmRunNetwork();
    if (choice === null) return false;
    network = choice;
    result = await startRun(project, options, network);
  }
  if (result === "confirm_codex_trust") {
    await confirmCodexTrust(project);
    result = await startRun(project, options, network, undefined, true);
  } else if (typeof result === "object") {
    await confirmAgentTrust(project, result.confirm_trust.agents);
    result = await startRun(project, options, network, undefined, true);
  }
  return result === "started";
}

const deferredCodexTrust = new Set<string>();
const deferredAgentTrust = new Set<string>();

const AGENT_TRUST_LABELS: Record<string, { name: string; effect: string }> = {
  claude: { name: "Claude Code", effect: "許可したコマンド（.claude/settings.json の permissions.allow）が効かず、承認待ちで止まります" },
  codex: { name: "Codex", effect: "プロジェクトの Codex の設定（.codex/）と、git push などを止める決まり（rules）が効きません" },
  gemini: { name: "Gemini CLI", effect: "プロジェクトの .gemini/settings.json を読みません" },
  agy: { name: "Antigravity", effect: "開くたびに、このフォルダーを信頼するかを聞きます" },
};

export function agentTrustLabel(agent: string): string {
  return AGENT_TRUST_LABELS[agent]?.name ?? agent;
}

/**
 * New のあとの信頼の確認。reifu 018 からは Phase 0 で開くエージェント（reifu の名前）だけを聞く。
 * `trust` のない reifu では、010 の Codex だけの確認のまま。
 */
export async function checkNewProjectTrust(project: string, agent: string | null, warn: (message: string) => void): Promise<void> {
  const trusts = await agentTrustStatus(project);
  if (trusts != null) {
    const trust = agent === null ? undefined : trusts[agent];
    if (agent !== null && trust === "unknown") await confirmAgentTrust(project, [agent]);
    if (agent !== null && trust === "untrusted") warn(`${agent} の設定で、このプロジェクトは信頼しないことになっています`);
    return;
  }
  const trust = await codexTrustStatus(project);
  if (trust === "unknown") await confirmCodexTrust(project);
  if (trust === "untrusted") warn("Codex の設定で、このプロジェクトは信頼しないことになっています。rules は効きません");
}

async function confirmCodexTrust(project: string): Promise<void> {
  const key = normalizePathKey(project);
  if (deferredCodexTrust.has(key)) return;
  const choice = await new Promise<boolean>((resolve) => {
    const dialog = openDialog("Codex の信頼");
    dialog.addEventListener("close", () => resolve(false), { once: true });
    const footer = document.createElement("footer");
    footer.append(
      dialogButton("今はしない", () => dialog.close()),
      dialogButton("信頼する", () => { resolve(true); dialog.close(); }, true),
    );
    dialog.append(
      dialogText("h2", "Codex の信頼"),
      dialogText("p", "Codex は、このプロジェクトをまだ信頼していません。信頼していないと、プロジェクトの Codex の設定と、git push などを止める決まり（rules）が効きません（ネットワークの設定は reifu が直接渡すので効きます）。Codex の設定（~/.codex/config.toml）に、このプロジェクトを信頼することを書き足しますか？"),
      footer,
    );
  });
  if (choice) await trustCodex(project);
  else deferredCodexTrust.add(key);
}

/** 未信頼のエージェントをまとめて聞く。「今はしない」はプロジェクトとエージェントの組ごとにアプリの終了まで覚える。 */
async function confirmAgentTrust(project: string, agents: string[]): Promise<void> {
  const key = (agent: string) => `${normalizePathKey(project)}\n${agent}`;
  const asked = agents.filter((agent) => !deferredAgentTrust.has(key(agent)));
  if (asked.length === 0) return;
  const choice = await new Promise<boolean>((resolve) => {
    const dialog = openDialog("エージェントの信頼");
    dialog.addEventListener("close", () => resolve(false), { once: true });
    const footer = document.createElement("footer");
    footer.append(
      dialogButton("今はしない", () => dialog.close()),
      dialogButton("信頼する", () => { resolve(true); dialog.close(); }, true),
    );
    const list = document.createElement("ul");
    for (const agent of asked) {
      const effect = AGENT_TRUST_LABELS[agent]?.effect;
      list.append(dialogText("li", effect === undefined ? agentTrustLabel(agent) : `${agentTrustLabel(agent)}: ${effect}`));
    }
    dialog.append(
      dialogText("h2", "エージェントの信頼"),
      dialogText("p", "次のエージェントが、このプロジェクトをまだ信頼していません。"),
      list,
      dialogText("p", "それぞれのエージェントの利用者の設定に、このプロジェクトを信頼することを書き足しますか？（元のファイルは .reifu-backup に残します）"),
      footer,
    );
  });
  if (choice) await trustAgents(project, asked);
  else for (const agent of asked) deferredAgentTrust.add(key(agent));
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
    const phase = "recovery" in result ? result.recovery.phase : result.phase;
    if (phase) body.append(dialogText("p", phase));
    const agent = dialogButton("エージェントに調べさせる", () => {
      if (launch !== null) void runAction(launch);
    });
    agent.disabled = launch === null;
    if (launch === null) body.append(dialogText("p", "最初の指示（prompt_args）に対応するエージェントを選んでください。"));
    footer.append(agent);
    switch (result.cause) {
      case "network":
      case "codex_trust": {
        const trust = result.cause === "codex_trust";
        const action = trust ? "信頼して続ける" : "ネットワークを許して続ける";
        const report = result.recovery.report;
        body.append(dialogText("p", trust
          ? "Codex がこのプロジェクトを信頼していないので、ネットワークの設定が効いていなかった可能性があります（reifu 0.10.0 より前）。"
          : "ネットワークが許されていないのが原因の可能性が高いです。"));
        if (report !== null) {
          body.append(dialogText("h3", "BLOCKED_REPORT.md"), dialogText("pre", report));
          body.append(dialogText("p", `「${action}」を押すと、表示した報告書を削除します。`));
        }
        body.append(dialogText("p", trust
          ? "Codex の設定（~/.codex/config.toml）にこのプロジェクトの信頼を登録し、同じフェーズから再開します。"
          : "設定を変更し、未コミットの変更を許可して、同じフェーズから再開します。"));
        footer.append(dialogButton(action, () => {
          void runAction(async () => {
            await startRun(project, undefined, undefined, result.recovery);
            onStarted();
          });
        }, true));
        break;
      }
      case "agent_trust": {
        const names = result.agents.map(agentTrustLabel).join("・");
        const report = result.recovery.report;
        body.append(dialogText("p", `${names} がこのプロジェクトを信頼していないので、許可したコマンドが承認待ちになって止まった可能性が高いです。`));
        if (report !== null) {
          body.append(dialogText("h3", "BLOCKED_REPORT.md"), dialogText("pre", report));
          body.append(dialogText("p", "「信頼して続ける」を押すと、表示した報告書を削除します。"));
        }
        body.append(dialogText("p", `${names} の設定にこのプロジェクトの信頼を登録し、未コミットの変更を許可して、同じフェーズから再開します（ネットワークの設定は変えません）。`));
        footer.append(dialogButton("信頼して続ける", () => {
          void runAction(async () => {
            await startRun(project, undefined, undefined, result.recovery);
            onStarted();
          });
        }, true));
        break;
      }
      case "timeout": {
        const choices = longerTimeouts(result.timeout);
        const limit = result.timeout === null ? "" : `（${result.timeout}）`;
        body.append(dialogText("p", choices.length
          ? `1 回の制限時間${limit}を超えたので止まりました。フェーズが大きいときは、時間を延ばして同じところから続けられます（ネットワークの設定は変えません）。`
          : `1 回の制限時間${limit}を超えたので止まりました。これより長くは GUI から選べないので、フェーズを分けるか、ターミナルで reifu run --resume --timeout を指定してください。`));
        for (const minutes of choices) {
          footer.append(dialogButton(`${timeoutLabel(minutes)}に延ばして再開`, () => {
            void runAction(async () => {
              await startRun(project, undefined, undefined, { ...result.recovery, timeout_minutes: minutes });
              onStarted();
            });
          }, minutes === choices[0]));
        }
        break;
      }
      case "gate_failed": {
        const command = result.command === null ? "" : `（${result.command}）`;
        body.append(dialogText("p", `コミット前の検査${command}が、${result.attempts} 回直させても通りませんでした。変更はコミットせずに残っています。ログを見て直してから「再開」を押すと、検査からやり直します。`));
        break;
      }
      case "agent_report": {
        body.append(dialogText("p", agentReportMessage(result.kind)));
        if (result.error !== null) body.append(dialogText("pre", result.error));
        break;
      }
      case "usage_limit": {
        body.append(dialogText("p", usageLimitMessage(result.agent, result.until)));
        footer.append(clearLimitButton(result.agent, result.agent, () => dialog.close()));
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

/** 担当の報告で止まったときの説明（reifu 022）。 */
export function agentReportMessage(kind: string): string {
  return kind === "implement_incomplete"
    ? "実装担当が「最後まで実装できなかった」と報告したので、コミットせずに止まりました。変更は残っています。理由を見て直すか、フェーズを分けてから「再開」を押すと、実装からやり直します。"
    : "レビュー担当がこのフェーズを完了にしない（または判定を書かなかった）と報告したので、次のフェーズに進まずに止まりました。変更はコミットせずに残っています。理由を見て直してから「再開」を押すと、レビューからやり直します。";
}

/** 上限で止まったときの説明。復帰の時刻を過ぎていれば、そのまま再開できると伝える。 */
export function usageLimitMessage(agent: string, until: string | null, now: Date = new Date()): string {
  const reset = until === null ? null : Date.parse(until);
  if (reset !== null && !Number.isNaN(reset) && reset <= now.getTime()) {
    return `${agent} の利用の上限で止まりました。復帰する時刻を過ぎたので、「再開」で同じところから続けられます。`;
  }
  const detail = describeLimit({ detected_at: "", until, message: "" }, now).replace(/^上限中・/, "");
  return `${agent} の利用の上限に達しました（${detail}）。「再開」で実装担当を変えて続けるか、復帰してから再開してください。課金でリセットしたときは「上限を解除」を押してください。`;
}
