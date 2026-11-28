import type {
  AgentDef,
  LinkCommandReport,
  LinkReport,
  NextActionKind,
  PhaseStatus,
  ProjectStatusResponse,
  Stage,
  StageInfo,
  SyncReport,
} from "./api";
import type { PromptKind } from "./api";
import { normalizePathKey } from "./projects";

export type StatusTone = "ok" | "info" | "warn" | "danger" | "neutral";

export type ReifuBusyOp =
  | "sync_preview"
  | "sync_apply"
  | "link_check"
  | "link_repair"
  | "link_force";

export interface ProjectReifuUiState {
  statusRes: ProjectStatusResponse | null;
  loadingStatus: boolean;
  busyOp: ReifuBusyOp | null;
  syncPreview: SyncReport | null;
  linkReport: LinkCommandReport | null;
  confirmForceLink: boolean;
  statusGeneration: number;
}

export type ReifuStateStore = Map<string, ProjectReifuUiState>;

export function createEmptyReifuUiState(): ProjectReifuUiState {
  return {
    statusRes: null,
    loadingStatus: false,
    busyOp: null,
    syncPreview: null,
    linkReport: null,
    confirmForceLink: false,
    statusGeneration: 0,
  };
}

export function getOrCreateProjectReifuState(
  store: ReifuStateStore,
  projectPath: string,
): ProjectReifuUiState {
  const key = normalizePathKey(projectPath);
  const existing = store.get(key);
  if (existing !== undefined) {
    return existing;
  }
  const created = createEmptyReifuUiState();
  store.set(key, created);
  return created;
}

export interface StageActionButton {
  kind: NextActionKind;
  label: string;
  enabled: boolean;
  promptKind: PromptKind | null;
  disabledReason: string | null;
}

export interface StageViewModel {
  loading: boolean;
  reifuMissing: boolean;
  gitMissing: boolean;
  stage: StageInfo | null;
  badgeTone: StatusTone;
  actionButton: StageActionButton | null;
  errorMessage: string | null;
}

function stageTone(stage: Stage): StatusTone {
  switch (stage) {
    case "done":
      return "ok";
    case "running":
    case "ready":
    case "design_pending":
      return "info";
    case "not_reifu":
    case "no_git":
    case "uncommitted":
      return "warn";
    case "blocked":
      return "danger";
  }
}

function buildActionButton(
  stage: StageInfo,
  selectedAgent: AgentDef | null,
  status: ProjectStatusResponse,
): StageActionButton {
  switch (stage.action) {
    case "start_phase0":
    case "start_add_feature": {
      const promptKind: PromptKind =
        stage.action === "start_phase0" ? "phase0" : "add_feature";
      if (selectedAgent === null) {
        return {
          kind: stage.action,
          label: stage.action_label,
          enabled: false,
          promptKind,
          disabledReason: "設定でエージェントを有効にしてください",
        };
      }
      if (selectedAgent.prompt_args.length === 0) {
        return {
          kind: stage.action,
          label: stage.action_label,
          enabled: false,
          promptKind,
          disabledReason: `${selectedAgent.name} は最初の指示（prompt_args）に対応していません`,
        };
      }
      return {
        kind: stage.action,
        label: stage.action_label,
        enabled: true,
        promptKind,
        disabledReason: null,
      };
    }
    case "init_reifu":
    case "git_init":
    case "commit_design": {
      const enabled = stage.action === "init_reifu" ? status.reifu_available : status.git_available;
      return {
        kind: stage.action,
        label: stage.action_label,
        enabled,
        promptKind: null,
        disabledReason: enabled ? null : stage.action === "init_reifu"
          ? "reifu.exe が見つかりません"
          : "Git が見つかりません",
      };
    }
    case "start_run":
    case "resume_run":
      return {
        kind: stage.action,
        label: stage.action_label,
        enabled: status.reifu_available && status.git_available,
        promptKind: null,
        disabledReason: !status.reifu_available ? "reifu が見つかりません" : !status.git_available ? "Git が見つかりません" : null,
      };
    case "cancel_run":
      return { kind: stage.action, label: stage.action_label, enabled: true, promptKind: null, disabledReason: null };
  }
}

/**
 * `get_project_status` の結果と選択中エージェントから、段階表示カードの ViewModel を組み立てる。
 */
export function buildStageViewModel(
  statusRes: ProjectStatusResponse | null,
  selectedAgent: AgentDef | null,
  loading: boolean,
): StageViewModel {
  if (statusRes === null) {
    return {
      loading,
      reifuMissing: false,
      gitMissing: false,
      stage: null,
      badgeTone: "neutral",
      actionButton: null,
      errorMessage: null,
    };
  }

  const reifuMissing = !statusRes.reifu_available;
  const gitMissing = !statusRes.git_available;
  const stage = statusRes.stage;
  const badgeTone = stage !== null ? stageTone(stage.stage) : "neutral";
  const actionButton =
    stage !== null ? buildActionButton(stage, selectedAgent, statusRes) : null;
  const errorMessage = statusRes.status_error?.message ?? null;

  return {
    loading,
    reifuMissing,
    gitMissing,
    stage,
    badgeTone,
    actionButton,
    errorMessage,
  };
}

export interface TargetSummaryItem {
  name: string;
  path: string;
  status: string;
  hasIssue: boolean;
}

export interface ReifuPanelSummary {
  kind: "loading" | "not_reifu" | "reifu_missing" | "error" | "ready";
  message: string | null;
  canOperate: boolean;
  linksSummary: {
    text: string;
    hasIssues: boolean;
    items: LinkReport[];
  };
  targetsSummary: {
    text: string;
    hasIssues: boolean;
    items: TargetSummaryItem[];
  };
  phasesSummary: {
    count: number;
    text: string;
    phases: string[];
  };
  gitSummary: {
    text: string;
    tone: StatusTone;
  };
  latestRunSummary: {
    text: string;
    blocked: boolean;
    tone: StatusTone;
  };
}

const TARGET_OK_STATUSES = new Set(["IN_SYNC", "SKIPPED"]);

/**
 * `sync` の結果に警告またはドリフト・競合が含まれるか判定する（02 §5.2: Exit 2 を結果として表示）。
 */
export function hasSyncAlerts(report: SyncReport): boolean {
  if (report.warnings.length > 0) {
    return true;
  }
  return Object.values(report.targets).some(
    (t) => t.status === "DRIFTED" || t.status === "CONFLICT",
  );
}

function phaseStatusLabel(status: PhaseStatus): string {
  switch (status) {
    case "pending":
      return "待機中";
    case "implementing":
      return "実装中";
    case "implemented":
      return "実装済み";
    case "reviewing":
      return "レビュー中";
    case "completed":
      return "完了";
    case "failed":
      return "失敗";
    case "blocked":
      return "停止";
    case "other":
      return "その他";
  }
}

/**
 * `get_project_status` の結果から reifu パネルの要約モデルを組み立てる。
 */
export function buildReifuPanelSummary(
  statusRes: ProjectStatusResponse | null,
  loading: boolean,
): ReifuPanelSummary {
  const emptySummary: Omit<ReifuPanelSummary, "kind" | "message" | "canOperate"> = {
    linksSummary: { text: "-", hasIssues: false, items: [] },
    targetsSummary: { text: "-", hasIssues: false, items: [] },
    phasesSummary: { count: 0, text: "-", phases: [] },
    gitSummary: { text: "-", tone: "neutral" },
    latestRunSummary: { text: "-", blocked: false, tone: "neutral" },
  };

  if (statusRes === null) {
    return {
      kind: "loading",
      message: loading ? "reifu の状態を取得しています..." : "状態は未取得です",
      canOperate: false,
      ...emptySummary,
    };
  }

  if (!statusRes.has_reifu_config) {
    return {
      kind: "not_reifu",
      message: "reifu 未導入（.reifu.jsonc がありません）",
      canOperate: false,
      ...emptySummary,
    };
  }

  if (!statusRes.reifu_available) {
    return {
      kind: "reifu_missing",
      message:
        "reifu.exe が見つからないため、reifu を使う操作は無効です。PATH または設定の reifu_path を確認してください。",
      canOperate: false,
      ...emptySummary,
    };
  }

  if (statusRes.status === null) {
    return {
      kind: "error",
      message:
        statusRes.status_error?.message ?? "reifu status の取得に失敗しました",
      canOperate: false,
      ...emptySummary,
    };
  }

  const report = statusRes.status;
  const allLinks = [...report.links, ...report.skills];
  const linkIssueCount = allLinks.filter((l) => l.status !== "OK").length;
  const linksHasIssues = linkIssueCount > 0;
  const linksText =
    allLinks.length === 0
      ? "対象なし"
      : linkIssueCount === 0
        ? `正常（${allLinks.length} 件）`
        : `問題あり（${linkIssueCount} / ${allLinks.length} 件）`;

  const targetEntries = Object.entries(report.targets).sort(([a], [b]) =>
    a.localeCompare(b),
  );
  const targetItems: TargetSummaryItem[] = targetEntries.map(([name, t]) => ({
    name,
    path: t.path,
    status: t.status,
    hasIssue: !TARGET_OK_STATUSES.has(t.status),
  }));
  const targetIssueCount = targetItems.filter((t) => t.hasIssue).length;
  const targetsText =
    targetItems.length === 0
      ? "対象なし"
      : targetIssueCount === 0
        ? `同期済み（${targetItems.length} 件）`
        : `要確認（${targetIssueCount} / ${targetItems.length} 件）`;

  const phases = report.runner.phases;
  const phasesText = phases.length === 0 ? "0 件（未作成）" : `${phases.length} 件`;

  let gitSummary: { text: string; tone: StatusTone };
  if (!report.runner.git_repo) {
    gitSummary = { text: "Git 未初期化", tone: "warn" };
  } else if (report.runner.git_dirty) {
    gitSummary = { text: "未コミットの変更あり", tone: "warn" };
  } else {
    gitSummary = { text: "クリーン", tone: "ok" };
  }

  const latest = report.runner.latest_run;
  const blocked = report.runner.blocked;
  let latestRunSummary: { text: string; blocked: boolean; tone: StatusTone };
  if (latest === null) {
    latestRunSummary = blocked
      ? { text: "BLOCKED（BLOCKED_REPORT.md あり）", blocked: true, tone: "danger" }
      : { text: "未実行", blocked: false, tone: "neutral" };
  } else {
    const label = phaseStatusLabel(latest.status);
    const progress = `${latest.completed} / ${latest.total}`;
    const tone: StatusTone =
      blocked || latest.status === "blocked" || latest.status === "failed"
        ? "danger"
        : latest.status === "completed" && latest.total > 0 && latest.completed === latest.total
          ? "ok"
          : "info";
    const blockedSuffix = blocked ? "（BLOCKED）" : "";
    latestRunSummary = {
      text: `${label} (${progress})${blockedSuffix}`,
      blocked,
      tone,
    };
  }

  return {
    kind: "ready",
    message: null,
    canOperate: true,
    linksSummary: {
      text: linksText,
      hasIssues: linksHasIssues,
      items: allLinks,
    },
    targetsSummary: {
      text: targetsText,
      hasIssues: targetIssueCount > 0,
      items: targetItems,
    },
    phasesSummary: {
      count: phases.length,
      text: phasesText,
      phases,
    },
    gitSummary,
    latestRunSummary,
  };
}

export interface StageSlotCallbacks {
  onNextPromptAction: (promptKind: PromptKind) => void;
  onRefreshStatus: () => void;
  onSetupAction: (kind: NextActionKind) => void;
}

export function renderStageSlot(
  container: HTMLElement,
  vm: StageViewModel,
  callbacks: StageSlotCallbacks,
): void {
  container.replaceChildren();

  const card = document.createElement("section");
  card.className = `stage-card stage-tone-${vm.badgeTone}`;
  card.setAttribute("aria-label", "プロジェクトの段階と次にやること");

  if (vm.stage === null) {
    const row = document.createElement("div");
    row.className = "stage-header-row";

    const msg = document.createElement("span");
    msg.className = "stage-description";
    if (vm.loading) {
      msg.textContent = "プロジェクトの段階を確認しています...";
    } else if (vm.reifuMissing) {
      msg.textContent =
        "reifu.exe が見つからないため、段階を判定できません。PATH または設定の reifu_path を確認してください。";
    } else if (vm.errorMessage !== null) {
      msg.textContent = `段階を取得できませんでした: ${vm.errorMessage}`;
    } else {
      msg.textContent = "プロジェクトの段階は未取得です。";
    }

    const refreshBtn = document.createElement("button");
    refreshBtn.type = "button";
    refreshBtn.className = "btn";
    refreshBtn.textContent = vm.loading ? "更新中..." : "更新";
    refreshBtn.disabled = vm.loading;
    refreshBtn.addEventListener("click", () => callbacks.onRefreshStatus());

    row.append(msg, refreshBtn);
    card.appendChild(row);
    container.appendChild(card);
    return;
  }

  const topRow = document.createElement("div");
  topRow.className = "stage-header-row";

  const left = document.createElement("div");
  left.className = "stage-title-group";

  const badge = document.createElement("span");
  badge.className = `badge stage-badge stage-badge-${vm.badgeTone}`;
  badge.textContent = vm.stage.label;

  const nextLabel = document.createElement("span");
  nextLabel.className = "stage-next-title";
  nextLabel.textContent = `次: ${vm.stage.action_label}`;

  left.append(badge, nextLabel);

  const controls = document.createElement("div");
  controls.className = "stage-controls";

  if (vm.actionButton !== null) {
    const btn = document.createElement("button");
    btn.id = "stage-next-action-btn";
    btn.type = "button";
    btn.className = vm.actionButton.enabled ? "btn btn-primary" : "btn";
    btn.textContent = vm.actionButton.label;
    btn.disabled = !vm.actionButton.enabled;
    if (vm.actionButton.disabledReason !== null) {
      btn.title = vm.actionButton.disabledReason;
    }
    const promptKind = vm.actionButton.promptKind;
    if (vm.actionButton.enabled && promptKind !== null) {
      btn.addEventListener("click", () => callbacks.onNextPromptAction(promptKind));
    } else if (vm.actionButton.enabled) {
      const kind = vm.actionButton.kind;
      btn.addEventListener("click", () => callbacks.onSetupAction(kind));
    }
    controls.appendChild(btn);
  }

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "btn";
  refreshBtn.textContent = vm.loading ? "更新中..." : "更新";
  refreshBtn.disabled = vm.loading;
  refreshBtn.addEventListener("click", () => callbacks.onRefreshStatus());
  controls.appendChild(refreshBtn);

  topRow.append(left, controls);
  card.appendChild(topRow);

  const desc = document.createElement("p");
  desc.className = "stage-description";
  desc.textContent = vm.stage.description;
  card.appendChild(desc);

  if (vm.actionButton !== null && !vm.actionButton.enabled && vm.actionButton.disabledReason !== null) {
    const reason = document.createElement("p");
    reason.className = "stage-disabled-reason";
    reason.textContent = vm.actionButton.disabledReason;
    card.appendChild(reason);
  }

  if (vm.gitMissing) {
    const gitWarn = document.createElement("p");
    gitWarn.className = "stage-tool-warning";
    gitWarn.textContent =
      "Git（git.exe）が見つかりません。Git を使う操作は無効になります。";
    card.appendChild(gitWarn);
  }

  if (vm.reifuMissing) {
    const reifuWarn = document.createElement("p");
    reifuWarn.className = "stage-tool-warning";
    reifuWarn.textContent =
      "reifu.exe が見つかりません。reifu を使う操作は無効になります。";
    card.appendChild(reifuWarn);
  }

  container.appendChild(card);
}

export interface ReifuPanelCallbacks {
  onRefreshStatus: () => void;
  onPreviewSync: () => void;
  onApplySync: () => void;
  onDismissSync: () => void;
  onCheckLink: () => void;
  onRepairLink: () => void;
  onRequestForceLink: () => void;
  onCancelForceLink: () => void;
  onConfirmForceLink: () => void;
  onDismissLink: () => void;
}

export function renderReifuPanel(
  container: HTMLElement,
  uiState: ProjectReifuUiState,
  callbacks: ReifuPanelCallbacks,
  running = false,
): void {
  container.replaceChildren();

  const summary = buildReifuPanelSummary(uiState.statusRes, uiState.loadingStatus);
  const busy = running || uiState.busyOp !== null;

  const section = document.createElement("section");
  section.className = "reifu-panel";
  section.setAttribute("aria-label", "reifu パネル");

  // ヘッダー
  const header = document.createElement("div");
  header.className = "reifu-panel-header";

  const title = document.createElement("h3");
  title.className = "reifu-panel-title";
  title.textContent = "reifu";

  const actions = document.createElement("div");
  actions.className = "reifu-panel-actions";

  const refreshBtn = document.createElement("button");
  refreshBtn.id = "reifu-refresh-btn";
  refreshBtn.type = "button";
  refreshBtn.className = "btn";
  refreshBtn.textContent = uiState.loadingStatus ? "更新中..." : "更新";
  refreshBtn.disabled = uiState.loadingStatus;
  refreshBtn.addEventListener("click", () => callbacks.onRefreshStatus());

  const syncPreviewBtn = document.createElement("button");
  syncPreviewBtn.id = "reifu-sync-preview-btn";
  syncPreviewBtn.type = "button";
  syncPreviewBtn.className = "btn";
  syncPreviewBtn.textContent =
    uiState.busyOp === "sync_preview" ? "確認中..." : "sync を確認";
  syncPreviewBtn.disabled = !summary.canOperate || busy;
  syncPreviewBtn.addEventListener("click", () => callbacks.onPreviewSync());

  const linkCheckBtn = document.createElement("button");
  linkCheckBtn.id = "reifu-link-check-btn";
  linkCheckBtn.type = "button";
  linkCheckBtn.className = "btn";
  linkCheckBtn.textContent =
    uiState.busyOp === "link_check" ? "検査中..." : "link を検査";
  linkCheckBtn.disabled = !summary.canOperate || busy;
  linkCheckBtn.addEventListener("click", () => callbacks.onCheckLink());

  actions.append(refreshBtn, syncPreviewBtn, linkCheckBtn);
  header.append(title, actions);
  section.appendChild(header);

  const body = document.createElement("div");
  body.className = "reifu-panel-body";

  if (summary.kind !== "ready") {
    const notice = document.createElement("div");
    notice.className =
      summary.kind === "reifu_missing" || summary.kind === "error"
        ? "reifu-notice reifu-notice-warn"
        : "reifu-notice";
    notice.textContent = summary.message ?? "";
    body.appendChild(notice);
    section.appendChild(body);
    container.appendChild(section);
    return;
  }

  // 状態要約グリッド
  const grid = document.createElement("dl");
  grid.className = "reifu-summary-grid";

  appendSummaryItem(
    grid,
    "リンク",
    summary.linksSummary.text,
    summary.linksSummary.hasIssues ? "warn" : "ok",
    summary.linksSummary.items
      .map((l) => `${l.target}: ${l.status}${l.mode ? ` (${l.mode})` : ""}`)
      .join(" / "),
  );

  appendSummaryItem(
    grid,
    "同期",
    summary.targetsSummary.text,
    summary.targetsSummary.hasIssues ? "warn" : "ok",
    summary.targetsSummary.items
      .map((t) => `${t.name}: ${t.status}`)
      .join(" / "),
  );

  appendSummaryItem(
    grid,
    "フェーズ",
    summary.phasesSummary.text,
    summary.phasesSummary.count > 0 ? "info" : "neutral",
    summary.phasesSummary.phases.join(", "),
  );

  appendSummaryItem(
    grid,
    "Git",
    summary.gitSummary.text,
    summary.gitSummary.tone,
    "",
  );

  appendSummaryItem(
    grid,
    "最新ラン",
    summary.latestRunSummary.text,
    summary.latestRunSummary.tone,
    uiState.statusRes?.status?.runner.latest_run?.updated_at ?? "",
  );

  body.appendChild(grid);

  // sync dry-run 確認エリア
  if (!running && uiState.syncPreview !== null) {
    body.appendChild(renderSyncPreviewBox(uiState.syncPreview, uiState.busyOp, callbacks));
  }

  // link 検査結果エリア
  if (!running && uiState.linkReport !== null) {
    body.appendChild(
      renderLinkReportBox(
        uiState.linkReport,
        uiState.busyOp,
        uiState.confirmForceLink,
        callbacks,
      ),
    );
  }

  section.appendChild(body);
  container.appendChild(section);
}

function appendSummaryItem(
  grid: HTMLDListElement,
  label: string,
  value: string,
  tone: StatusTone,
  detail: string,
): void {
  const item = document.createElement("div");
  item.className = "reifu-summary-item";

  const dt = document.createElement("dt");
  dt.className = "reifu-summary-label";
  dt.textContent = label;

  const dd = document.createElement("dd");
  dd.className = `reifu-summary-value tone-${tone}`;
  dd.textContent = value;

  item.append(dt, dd);

  if (detail.length > 0) {
    const sub = document.createElement("div");
    sub.className = "reifu-summary-detail";
    sub.textContent = detail;
    item.appendChild(sub);
  }

  grid.appendChild(item);
}

function renderSyncPreviewBox(
  report: SyncReport,
  busyOp: ReifuBusyOp | null,
  callbacks: ReifuPanelCallbacks,
): HTMLElement {
  const box = document.createElement("div");
  box.className = "reifu-subpanel";
  box.setAttribute("aria-label", "sync 確認結果");

  const head = document.createElement("div");
  head.className = "reifu-subpanel-header";

  const heading = document.createElement("h4");
  heading.className = "reifu-subpanel-title";
  heading.textContent = report.dry_run
    ? "sync 確認（dry-run）"
    : "sync 適用結果";

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "btn";
  closeBtn.textContent = "閉じる";
  closeBtn.disabled = busyOp !== null;
  closeBtn.addEventListener("click", () => callbacks.onDismissSync());

  head.append(heading, closeBtn);
  box.appendChild(head);

  // 警告は目立つように表示
  if (report.warnings.length > 0) {
    const warnBox = document.createElement("div");
    warnBox.className = "reifu-warnings-alert";
    warnBox.setAttribute("role", "alert");

    const warnTitle = document.createElement("strong");
    warnTitle.className = "reifu-warnings-title";
    warnTitle.textContent = `警告（${report.warnings.length} 件）— 適用前に内容を確認してください`;

    const warnList = document.createElement("ul");
    warnList.className = "reifu-list";
    for (const w of report.warnings) {
      const li = document.createElement("li");
      li.textContent = w;
      warnList.appendChild(li);
    }

    warnBox.append(warnTitle, warnList);
    box.appendChild(warnBox);
  }

  // 変更予定ファイル
  const pathsTitle = document.createElement("div");
  pathsTitle.className = "reifu-subpanel-label";
  pathsTitle.textContent = `変更ファイル（${report.changed_paths.length} 件）`;
  box.appendChild(pathsTitle);

  if (report.changed_paths.length === 0) {
    const none = document.createElement("p");
    none.className = "reifu-empty-note";
    none.textContent = "変更はありません。";
    box.appendChild(none);
  } else {
    const list = document.createElement("ul");
    list.className = "reifu-list reifu-code-list";
    for (const p of report.changed_paths) {
      const li = document.createElement("li");
      li.textContent = p;
      list.appendChild(li);
    }
    box.appendChild(list);
  }

  // 各エージェントの同期状態
  const targets = Object.entries(report.targets).sort(([a], [b]) =>
    a.localeCompare(b),
  );
  if (targets.length > 0) {
    const tList = document.createElement("ul");
    tList.className = "reifu-kv-list";
    for (const [name, t] of targets) {
      const li = document.createElement("li");
      li.className = "reifu-kv-item";
      const isAlert = t.status === "DRIFTED" || t.status === "CONFLICT";
      const badge = document.createElement("span");
      badge.className = isAlert ? "badge badge-missing" : "badge badge-link";
      badge.textContent = t.status;
      const text = document.createElement("span");
      text.textContent = `${name} (${t.path})`;
      li.append(text, badge);
      tList.appendChild(li);
    }
    box.appendChild(tList);
  }

  if (report.dry_run) {
    const footer = document.createElement("div");
    footer.className = "reifu-subpanel-footer";

    const applyBtn = document.createElement("button");
    applyBtn.id = "reifu-sync-apply-btn";
    applyBtn.type = "button";
    applyBtn.className = "btn btn-primary";
    applyBtn.textContent = busyOp === "sync_apply" ? "適用中..." : "適用";
    applyBtn.disabled = busyOp !== null;
    applyBtn.addEventListener("click", () => callbacks.onApplySync());

    const cancelBtn = document.createElement("button");
    cancelBtn.type = "button";
    cancelBtn.className = "btn";
    cancelBtn.textContent = "キャンセル";
    cancelBtn.disabled = busyOp !== null;
    cancelBtn.addEventListener("click", () => callbacks.onDismissSync());

    footer.append(applyBtn, cancelBtn);
    box.appendChild(footer);
  }

  return box;
}

function renderLinkReportBox(
  report: LinkCommandReport,
  busyOp: ReifuBusyOp | null,
  confirmForceLink: boolean,
  callbacks: ReifuPanelCallbacks,
): HTMLElement {
  const box = document.createElement("div");
  box.className = "reifu-subpanel";
  box.setAttribute("aria-label", "link 検査結果");

  const head = document.createElement("div");
  head.className = "reifu-subpanel-header";

  const heading = document.createElement("h4");
  heading.className = "reifu-subpanel-title";
  heading.textContent = report.has_issues
    ? "link 検査結果（問題あり）"
    : "link 検査結果（正常）";

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "btn";
  closeBtn.textContent = "閉じる";
  closeBtn.disabled = busyOp !== null;
  closeBtn.addEventListener("click", () => callbacks.onDismissLink());

  head.append(heading, closeBtn);
  box.appendChild(head);

  if (report.links.length === 0 && report.skills.length === 0) {
    const none = document.createElement("p");
    none.className = "reifu-empty-note";
    none.textContent = "リンク対象はありません。";
    box.appendChild(none);
  } else {
    const list = document.createElement("ul");
    list.className = "reifu-kv-list";
    for (const item of [...report.links, ...report.skills]) {
      const li = document.createElement("li");
      li.className = "reifu-kv-item";
      const label = document.createElement("span");
      label.textContent = item.mode ? `${item.target} (${item.mode})` : item.target;
      const badge = document.createElement("span");
      badge.className =
        item.status === "OK" ? "badge badge-workspace" : "badge badge-missing";
      badge.textContent = item.status;
      li.append(label, badge);
      list.appendChild(li);
    }
    box.appendChild(list);
  }

  if (confirmForceLink) {
    const confirmBox = document.createElement("div");
    confirmBox.className = "reifu-warnings-alert";
    confirmBox.setAttribute("role", "alert");

    const text = document.createElement("p");
    text.className = "reifu-confirm-text";
    text.textContent =
      "強制再構築（reifu link --force）を実行すると、既存のリンク先ファイルを上書きして再作成します。続行しますか？";

    const btns = document.createElement("div");
    btns.className = "reifu-subpanel-footer";

    const execBtn = document.createElement("button");
    execBtn.id = "reifu-link-force-confirm-btn";
    execBtn.type = "button";
    execBtn.className = "btn btn-danger";
    execBtn.textContent =
      busyOp === "link_force" ? "再構築中..." : "強制再構築を実行";
    execBtn.disabled = busyOp !== null;
    execBtn.addEventListener("click", () => callbacks.onConfirmForceLink());

    const cancelBtn = document.createElement("button");
    cancelBtn.type = "button";
    cancelBtn.className = "btn";
    cancelBtn.textContent = "キャンセル";
    cancelBtn.disabled = busyOp !== null;
    cancelBtn.addEventListener("click", () => callbacks.onCancelForceLink());

    btns.append(execBtn, cancelBtn);
    confirmBox.append(text, btns);
    box.appendChild(confirmBox);
  } else {
    const footer = document.createElement("div");
    footer.className = "reifu-subpanel-footer";

    const repairBtn = document.createElement("button");
    repairBtn.id = "reifu-link-repair-btn";
    repairBtn.type = "button";
    repairBtn.className = "btn btn-primary";
    repairBtn.textContent = busyOp === "link_repair" ? "修復中..." : "修復";
    repairBtn.disabled = busyOp !== null;
    repairBtn.addEventListener("click", () => callbacks.onRepairLink());

    const forceBtn = document.createElement("button");
    forceBtn.id = "reifu-link-force-btn";
    forceBtn.type = "button";
    forceBtn.className = "btn btn-danger-outline";
    forceBtn.textContent = "強制再構築...";
    forceBtn.disabled = busyOp !== null;
    forceBtn.addEventListener("click", () => callbacks.onRequestForceLink());

    footer.append(repairBtn, forceBtn);
    box.appendChild(footer);
  }

  return box;
}
