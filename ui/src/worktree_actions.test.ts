import { describe, expect, it } from "vitest";
import type { ProjectListItem, ProjectOverview } from "./api";
import { buildWorktreeActionsModel, isEnvFilePath } from "./worktree_actions";

function makeProject(overrides: Partial<ProjectListItem> = {}): ProjectListItem {
  return {
    path: "C:\\hub\\feat-a",
    name: "myhub / feat-a",
    registered: false,
    missing: false,
    last_opened_at: null,
    group_key: "c:\\hub\\.bare",
    group_name: "myhub",
    branch: "feat-a",
    is_base: false,
    ...overrides,
  };
}

function makeOverview(ahead: number, behind = 0, dirty = false): ProjectOverview {
  return {
    project: "C:\\hub\\feat-a",
    stage: "done",
    stage_label: "完了",
    completed: 2,
    total: 2,
    phases: [],
    worktree: {
      base_branch: "main",
      ahead,
      behind,
      dirty,
    },
  };
}

describe("worktree_actions", () => {
  it("hides merge and remove actions for base worktree and non-worktree projects", () => {
    const base = makeProject({ is_base: true, branch: "main" });
    expect(
      buildWorktreeActionsModel({
        project: base,
        overview: null,
        stage: "done",
        isRunning: false,
        isChatting: false,
      }),
    ).toEqual({ merge: null, remove: null });

    expect(
      buildWorktreeActionsModel({
        project: makeProject({ group_key: null, is_base: false }),
        overview: { ...makeOverview(1), worktree: null },
        stage: "done",
        isRunning: false,
        isChatting: false,
      }),
    ).toEqual({ merge: null, remove: null });
  });

  it("enables merge when done, clean, ahead > 0, and idle; disables remove while ahead > 0", () => {
    const model = buildWorktreeActionsModel({
      project: makeProject(),
      overview: makeOverview(2, 1, false),
      stage: "done",
      isRunning: false,
      isChatting: false,
    });
    expect(model.merge).toEqual({
      label: "main にマージ",
      disabled: false,
      reason: null,
    });
    expect(model.remove?.disabled).toBe(true);
    expect(model.remove?.reason).toContain("取り込んでいない");
  });

  it("disables merge with clear reasons for non-done, dirty, running, and chatting", () => {
    const project = makeProject();
    expect(
      buildWorktreeActionsModel({
        project,
        overview: makeOverview(1, 0, false),
        stage: "ready",
        isRunning: false,
        isChatting: false,
      }).merge?.disabled,
    ).toBe(true);

    expect(
      buildWorktreeActionsModel({
        project,
        overview: makeOverview(1, 0, true),
        stage: "done",
        isRunning: false,
        isChatting: false,
      }).merge?.reason,
    ).toContain("未コミット");

    expect(
      buildWorktreeActionsModel({
        project,
        overview: makeOverview(1, 0, false),
        stage: "done",
        isRunning: true,
        isChatting: false,
      }).merge?.reason,
    ).toContain("ランが実行中");

    expect(
      buildWorktreeActionsModel({
        project,
        overview: makeOverview(1, 0, false),
        stage: "done",
        isRunning: false,
        isChatting: true,
      }).merge?.reason,
    ).toContain("AI チャット");
  });

  it("hides merge and enables remove when ahead == 0 and clean and idle", () => {
    const model = buildWorktreeActionsModel({
      project: makeProject(),
      overview: makeOverview(0, 0, false),
      stage: "done",
      isRunning: false,
      isChatting: false,
    });
    expect(model.merge).toBeNull();
    expect(model.remove).toEqual({
      label: "ワークツリーを片付ける",
      disabled: false,
      reason: null,
    });
  });

  it("detects .env files case-insensitively across path separators", () => {
    expect(isEnvFilePath(".env")).toBe(true);
    expect(isEnvFilePath(".env.local")).toBe(true);
    expect(isEnvFilePath("apps/web/.ENV.production")).toBe(true);
    expect(isEnvFilePath("apps\\web\\.env")).toBe(true);
    expect(isEnvFilePath("environment.ts")).toBe(false);
    expect(isEnvFilePath("dist/")).toBe(false);
  });
});
