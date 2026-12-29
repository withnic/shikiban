use serde::{Deserialize, Serialize};

use crate::reifu::{PhaseStatus, RunSummary, StatusReport};

/// プロジェクトの段階（02 §4.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    NotReifu,
    NoGit,
    Running,
    Blocked,
    DesignPending,
    Uncommitted,
    Ready,
    Done,
}

/// 段階に応じた「次にやること」の操作種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextActionKind {
    InitReifu,
    GitInit,
    CancelRun,
    ResumeRun,
    StartPhase0,
    CommitDesign,
    StartRun,
    StartAddFeature,
}

/// 段階の判定結果と「次にやること」の表示情報。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageInfo {
    pub stage: Stage,
    pub label: String,
    pub description: String,
    pub action: NextActionKind,
    pub action_label: String,
    pub resume_recommended: bool,
}

/// 段階の判定への入力（02 §4.2）。
#[derive(Debug, Clone, Copy)]
pub struct StageInput<'a> {
    pub has_reifu_config: bool,
    pub status: Option<&'a StatusReport>,
    pub is_running: bool,
}

/// 02 §4.2 の優先順に従ってプロジェクトの段階と「次にやること」を判定する。
///
/// `.reifu.jsonc` が存在し、ランも実行中でなく、かつ `status` が取得できていない場合は `None` を返す。
pub fn determine_stage(input: &StageInput<'_>) -> Option<StageInfo> {
    // 1. not_reifu: .reifu.jsonc がない
    if !input.has_reifu_config {
        return Some(StageInfo {
            stage: Stage::NotReifu,
            label: "reifu 未導入".to_string(),
            description: "このフォルダーには .reifu.jsonc がありません。reifu を導入して開発フローを始めましょう。".to_string(),
            action: NextActionKind::InitReifu,
            action_label: "reifu を導入".to_string(),
            resume_recommended: false,
        });
    }

    // 2. no_git: runner.git_repo = false（status が取れている場合、running より優先）
    if let Some(status) = input.status {
        if !status.runner.git_repo {
            return Some(StageInfo {
                stage: Stage::NoGit,
                label: "Git 未初期化".to_string(),
                description:
                    "Git リポジトリが初期化されていません。先に Git を初期化してください。"
                        .to_string(),
                action: NextActionKind::GitInit,
                action_label: "Git を初期化".to_string(),
                resume_recommended: false,
            });
        }
    }

    // 3. running: このアプリでランを実行中
    if input.is_running {
        return Some(StageInfo {
            stage: Stage::Running,
            label: "実装中".to_string(),
            description: "このアプリで reifu run を実行中です。進み具合は下のランの欄に出ます。"
                .to_string(),
            action: NextActionKind::CancelRun,
            action_label: "中止".to_string(),
            resume_recommended: false,
        });
    }

    let status = input.status?;
    let runner = &status.runner;

    // 4. blocked: runner.blocked = true、または latest_run.status が blocked / failed
    //    ただし runner.phases が空でなく pending_phases が空配列かつ runner.blocked = false なら
    //    完了の台帳を正とし、最新ランが失敗でも blocked にしない。
    let all_phases_completed =
        !runner.phases.is_empty() && matches!(runner.pending_phases.as_deref(), Some([]));
    let run_blocked_or_failed = runner
        .latest_run
        .as_ref()
        .is_some_and(|r| matches!(r.status, PhaseStatus::Blocked | PhaseStatus::Failed));
    if runner.blocked || (!all_phases_completed && run_blocked_or_failed) {
        return Some(StageInfo {
            stage: Stage::Blocked,
            label: "停止".to_string(),
            description:
                "BLOCKED_REPORT.md またはログを確認して、run を再開（--resume）してください。"
                    .to_string(),
            action: NextActionKind::ResumeRun,
            action_label: "run を再開（--resume）".to_string(),
            resume_recommended: true,
        });
    }

    // 5. design_pending: runner.phases が空
    if runner.phases.is_empty() {
        return Some(StageInfo {
            stage: Stage::DesignPending,
            label: "設計前".to_string(),
            description:
                "prompts/phases/ にフェーズがありません。エージェントと対話して設計を進めましょう。"
                    .to_string(),
            action: NextActionKind::StartPhase0,
            action_label: "Phase 0 開始".to_string(),
            resume_recommended: false,
        });
    }

    // 6. uncommitted: runner.git_dirty = true
    if runner.git_dirty {
        return Some(StageInfo {
            stage: Stage::Uncommitted,
            label: "設計済み・未コミット".to_string(),
            description:
                "未コミットの変更があります。コミット対象を確認してからコミットしてください。"
                    .to_string(),
            action: NextActionKind::CommitDesign,
            action_label: "設計をコミット".to_string(),
            resume_recommended: false,
        });
    }

    // 7 & 8. ready / done
    let new_phases = runner.pending_phases.as_deref().unwrap_or_default();
    let latest_done = runner.latest_run.as_ref().is_some_and(is_run_done);
    if all_phases_completed || (latest_done && new_phases.is_empty()) {
        return Some(StageInfo {
            stage: Stage::Done,
            label: "完了".to_string(),
            description:
                "すべてのフェーズが完了しました。新しい機能を追加する場合は対話を始めてください。"
                    .to_string(),
            action: NextActionKind::StartAddFeature,
            action_label: "機能追加を始める".to_string(),
            resume_recommended: false,
        });
    }

    let resume_recommended = runner.latest_run.as_ref().is_some_and(is_interrupted_run);

    let description = if latest_done {
        format!("新しいフェーズ: {}", new_phases.join("、"))
    } else if resume_recommended {
        "中断されたランがあります。run を開始（--resume 既定）で続きから実行できます。".to_string()
    } else {
        "フェーズが揃っています。run を開始して実装とレビューを進めましょう。".to_string()
    };

    Some(StageInfo {
        stage: Stage::Ready,
        label: "実装待ち".to_string(),
        description,
        action: NextActionKind::StartRun,
        action_label: "run 開始".to_string(),
        resume_recommended,
    })
}

fn is_run_done(run: &RunSummary) -> bool {
    run.status == PhaseStatus::Completed && run.total > 0 && run.completed == run.total
}

fn is_interrupted_run(run: &RunSummary) -> bool {
    if run.total == 0 {
        return false;
    }
    run.completed < run.total
        || matches!(
            run.status,
            PhaseStatus::Pending
                | PhaseStatus::Implementing
                | PhaseStatus::Implemented
                | PhaseStatus::Reviewing
        )
}
