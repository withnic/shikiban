import { describe, expect, it } from "vitest";
import type {
  AgentDef,
  ProjectStatusResponse,
  StageInfo,
  StatusReport,
  SyncReport,
} from "./api";
import {
  buildReifuPanelSummary,
  buildStageViewModel,
  hasSyncAlerts,
} from "./reifu_panel";

const agentWithPrompt: AgentDef = {
  id: "claude",
  name: "Claude",
  command: ["claude"],
  prompt_args: ["{prompt}"],
  enabled: true,
};

const agentWithoutPrompt: AgentDef = {
  id: "custom",
  name: "CustomNoPrompt",
  command: ["custom"],
  prompt_args: [],
  enabled: true,
};

function makeStatusReport(overrides: Partial<StatusReport> = {}): StatusReport {
  return {
    root: "C:\\projects\\demo",
    env: "windows",
    state_missing: false,
    has_issues: false,
    links: [
      { target: "CLAUDE.md", status: "OK", mode: "hard" },
      { target: "GEMINI.md", status: "OK", mode: "hard" },
    ],
    skills: [],
    targets: {
      claude: { path: ".claude/settings.json", status: "IN_SYNC" },
      codex: { path: ".codex/config.toml", status: "IN_SYNC" },
    },
    runner: {
      blocked: false,
      git_repo: true,
      git_dirty: false,
      phases: ["01_foundation", "02_launch"],
      agents: [],
      latest_run: null,
    },
    ...overrides,
  };
}

function makeResponse(
  overrides: Partial<ProjectStatusResponse> = {},
): ProjectStatusResponse {
  return {
    project: "C:\\projects\\demo",
    has_reifu_config: true,
    reifu_available: true,
    git_available: true,
    status: makeStatusReport(),
    stage: {
      stage: "ready",
      label: "実装待ち",
      description: "run を開始してください",
      action: "start_run",
      action_label: "run 開始",
      resume_recommended: false,
    },
    status_error: null,
    ...overrides,
  };
}

describe("buildStageViewModel", () => {
  it("handles initial loading state", () => {
    const vm = buildStageViewModel(null, agentWithPrompt, true);
    expect(vm.loading).toBe(true);
    expect(vm.stage).toBeNull();
    expect(vm.actionButton).toBeNull();
  });

  it("enables Phase 0 and Add Feature buttons when selected agent supports prompt_args", () => {
    const phase0Stage: StageInfo = {
      stage: "design_pending",
      label: "設計前",
      description: "Phase 0 を始めてください",
      action: "start_phase0",
      action_label: "Phase 0 開始",
      resume_recommended: false,
    };
    const vm0 = buildStageViewModel(
      makeResponse({ stage: phase0Stage }),
      agentWithPrompt,
      false,
    );
    expect(vm0.actionButton?.enabled).toBe(true);
    expect(vm0.actionButton?.promptKind).toBe("phase0");
    expect(vm0.actionButton?.disabledReason).toBeNull();

    const addStage: StageInfo = {
      stage: "done",
      label: "完了",
      description: "完了しました",
      action: "start_add_feature",
      action_label: "機能追加を始める",
      resume_recommended: false,
    };
    const vmDone = buildStageViewModel(
      makeResponse({ stage: addStage }),
      agentWithPrompt,
      false,
    );
    expect(vmDone.badgeTone).toBe("ok");
    expect(vmDone.actionButton?.enabled).toBe(true);
    expect(vmDone.actionButton?.promptKind).toBe("add_feature");
  });

  it("disables Phase 0 / Add Feature with reason when agent has empty prompt_args or is missing", () => {
    const phase0Stage: StageInfo = {
      stage: "design_pending",
      label: "設計前",
      description: "Phase 0 を始めてください",
      action: "start_phase0",
      action_label: "Phase 0 開始",
      resume_recommended: false,
    };

    const vmNoPrompt = buildStageViewModel(
      makeResponse({ stage: phase0Stage }),
      agentWithoutPrompt,
      false,
    );
    expect(vmNoPrompt.actionButton?.enabled).toBe(false);
    expect(vmNoPrompt.actionButton?.disabledReason).toContain("prompt_args");

    const vmNoAgent = buildStageViewModel(
      makeResponse({ stage: phase0Stage }),
      null,
      false,
    );
    expect(vmNoAgent.actionButton?.enabled).toBe(false);
    expect(vmNoAgent.actionButton?.disabledReason).toContain("エージェント");
  });

  it("leaves the cancel button to the run card while running", () => {
    const running = {
      stage: "running",
      label: "実装中",
      description: "",
      action: "cancel_run",
      action_label: "中止",
      resume_recommended: false,
    } as const;
    expect(buildStageViewModel(makeResponse({ stage: running }), agentWithPrompt, false).actionButton).toBeNull();
  });

  it("enables stage actions when their tools are available", () => {
    const stages: StageInfo[] = [
      {
        stage: "not_reifu",
        label: "reifu 未導入",
        description: "",
        action: "init_reifu",
        action_label: "reifu を導入",
        resume_recommended: false,
      },
      {
        stage: "no_git",
        label: "Git 未初期化",
        description: "",
        action: "git_init",
        action_label: "Git を初期化",
        resume_recommended: false,
      },
      {
        stage: "uncommitted",
        label: "設計済み・未コミット",
        description: "",
        action: "commit_design",
        action_label: "設計をコミット",
        resume_recommended: false,
      },
      {
        stage: "ready",
        label: "実装待ち",
        description: "",
        action: "start_run",
        action_label: "run 開始",
        resume_recommended: false,
      },
      {
        stage: "blocked",
        label: "停止",
        description: "",
        action: "resume_run",
        action_label: "run を再開（--resume）",
        resume_recommended: true,
      },
    ];

    for (const stage of stages) {
      const vm = buildStageViewModel(
        makeResponse({ stage }),
        agentWithPrompt,
        false,
      );
      expect(vm.actionButton?.enabled).toBe(true);
      expect(vm.actionButton?.disabledReason).toBeNull();
      const missing = buildStageViewModel(
        makeResponse({ stage, reifu_available: false, git_available: false }),
        agentWithPrompt,
        false,
      );
      expect(missing.actionButton?.enabled).toBe(stage.action === "cancel_run");
      if (stage.action === "cancel_run") expect(missing.actionButton?.disabledReason).toBeNull();
      else expect(missing.actionButton?.disabledReason).toBeTruthy();
    }
  });

  it("surfaces reifuMissing and gitMissing flags", () => {
    const vm = buildStageViewModel(
      makeResponse({ reifu_available: false, git_available: false, stage: null }),
      agentWithPrompt,
      false,
    );
    expect(vm.reifuMissing).toBe(true);
    expect(vm.gitMissing).toBe(true);
  });
});

describe("buildReifuPanelSummary", () => {
  it("reports not_reifu when .reifu.jsonc is absent", () => {
    const summary = buildReifuPanelSummary(
      makeResponse({ has_reifu_config: false, status: null }),
      false,
    );
    expect(summary.kind).toBe("not_reifu");
    expect(summary.canOperate).toBe(false);
    expect(summary.message).toContain("reifu 未導入");
  });

  it("reports reifu_missing when reifu executable is not found", () => {
    const summary = buildReifuPanelSummary(
      makeResponse({ reifu_available: false, status: null }),
      false,
    );
    expect(summary.kind).toBe("reifu_missing");
    expect(summary.canOperate).toBe(false);
  });

  it("reports error when status failed to load", () => {
    const summary = buildReifuPanelSummary(
      makeResponse({
        status: null,
        status_error: { code: "reifu_failed", message: "構文エラー" },
      }),
      false,
    );
    expect(summary.kind).toBe("error");
    expect(summary.message).toBe("構文エラー");
  });

  it("summarizes healthy status report accurately", () => {
    const summary = buildReifuPanelSummary(makeResponse(), false);
    expect(summary.kind).toBe("ready");
    expect(summary.canOperate).toBe(true);
    expect(summary.linksSummary.hasIssues).toBe(false);
    expect(summary.linksSummary.text).toBe("正常（2 件）");
    expect(summary.targetsSummary.hasIssues).toBe(false);
    expect(summary.targetsSummary.text).toBe("同期済み（2 件）");
    expect(summary.phasesSummary.count).toBe(2);
    expect(summary.gitSummary.text).toBe("クリーン");
    expect(summary.latestRunSummary.text).toBe("未実行");
  });

  it("highlights link issues, drifted targets, dirty git, and blocked/failed latest run", () => {
    const report = makeStatusReport({
      has_issues: true,
      links: [
        { target: "CLAUDE.md", status: "DIFFERENT", mode: "hard" },
        { target: "GEMINI.md", status: "OK", mode: "hard" },
      ],
      targets: {
        claude: { path: ".claude/settings.json", status: "DRIFTED" },
        codex: { path: ".codex/config.toml", status: "IN_SYNC" },
      },
      runner: {
        blocked: true,
        git_repo: true,
        git_dirty: true,
        phases: ["01_foundation"],
        agents: [],
        latest_run: {
          run_id: "20261128T090000Z-abc",
          started_at: "2026-11-28T09:00:00Z",
          updated_at: "2026-11-28T09:10:00Z",
          status: "failed",
          completed: 0,
          total: 1,
        },
      },
    });

    const summary = buildReifuPanelSummary(makeResponse({ status: report }), false);
    expect(summary.linksSummary.hasIssues).toBe(true);
    expect(summary.linksSummary.text).toBe("問題あり（1 / 2 件）");
    expect(summary.targetsSummary.hasIssues).toBe(true);
    expect(summary.targetsSummary.text).toBe("要確認（1 / 2 件）");
    expect(summary.gitSummary.text).toBe("未コミットの変更あり");
    expect(summary.gitSummary.tone).toBe("warn");
    expect(summary.latestRunSummary.blocked).toBe(true);
    expect(summary.latestRunSummary.tone).toBe("danger");
    expect(summary.latestRunSummary.text).toContain("失敗");
    expect(summary.latestRunSummary.text).toContain("0 / 1");
  });

  it("does not mark links as having issues when only targets drifted", () => {
    const report = makeStatusReport({
      has_issues: true,
      links: [
        { target: "CLAUDE.md", status: "OK", mode: "hard" },
        { target: "GEMINI.md", status: "OK", mode: "hard" },
      ],
      skills: [],
      targets: {
        claude: { path: ".claude/settings.json", status: "DRIFTED" },
        codex: { path: ".codex/config.toml", status: "IN_SYNC" },
      },
    });

    const summary = buildReifuPanelSummary(makeResponse({ status: report }), false);
    expect(summary.linksSummary.hasIssues).toBe(false);
    expect(summary.linksSummary.text).toBe("正常（2 件）");
    expect(summary.targetsSummary.hasIssues).toBe(true);
    expect(summary.targetsSummary.text).toBe("要確認（1 / 2 件）");
  });

  it("includes skill links when summarizing link health", () => {
    const report = makeStatusReport({
      has_issues: true,
      links: [
        { target: "CLAUDE.md", status: "OK", mode: "hard" },
        { target: "GEMINI.md", status: "OK", mode: "hard" },
      ],
      skills: [
        { target: ".claude/skills/my-skill", status: "BROKEN", mode: "junction" },
      ],
    });

    const summary = buildReifuPanelSummary(makeResponse({ status: report }), false);
    expect(summary.linksSummary.hasIssues).toBe(true);
    expect(summary.linksSummary.text).toBe("問題あり（1 / 3 件）");
    expect(summary.linksSummary.items).toHaveLength(3);
  });
});

describe("hasSyncAlerts", () => {
  const baseSync: SyncReport = {
    root: "C:\\projects\\demo",
    dry_run: false,
    state_missing: false,
    changed_paths: [],
    warnings: [],
    targets: {
      claude: { path: ".claude/settings.json", status: "IN_SYNC" },
      gemini: { path: ".gemini/settings.json", status: "SKIPPED" },
    },
    skills: [],
  };

  it("returns false when there are no warnings or drifted/conflicted targets", () => {
    expect(hasSyncAlerts(baseSync)).toBe(false);
  });

  it("returns true when warnings, DRIFTED, or CONFLICT exist", () => {
    expect(
      hasSyncAlerts({
        ...baseSync,
        warnings: ["hook changed"],
      }),
    ).toBe(true);

    expect(
      hasSyncAlerts({
        ...baseSync,
        targets: {
          ...baseSync.targets,
          claude: { path: ".claude/settings.json", status: "DRIFTED" },
        },
      }),
    ).toBe(true);

    expect(
      hasSyncAlerts({
        ...baseSync,
        targets: {
          ...baseSync.targets,
          claude: { path: ".claude/settings.json", status: "CONFLICT" },
        },
      }),
    ).toBe(true);
  });
});
