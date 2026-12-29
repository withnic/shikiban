use std::collections::BTreeMap;

use shikiban_core::reifu::{PhaseStatus, RunSummary, RunnerStatus, StatusReport};
use shikiban_core::stage::{determine_stage, NextActionKind, Stage, StageInput};

fn make_status(runner: RunnerStatus) -> StatusReport {
    StatusReport {
        codex: None,
        agent_limits: Default::default(),
        gate: None,
        trust: None,
        recommended_preset: None,
        sandbox: None,
        root: r"C:\projects\sample".to_string(),
        env: Some("windows".to_string()),
        state_missing: false,
        has_issues: false,
        links: vec![],
        skills: vec![],
        targets: BTreeMap::new(),
        runner,
    }
}

fn make_run(status: PhaseStatus, completed: u32, total: u32) -> RunSummary {
    RunSummary {
        run_id: "20261128T090000Z-test".to_string(),
        started_at: "2026-11-28T09:00:00Z".to_string(),
        updated_at: "2026-11-28T09:10:00Z".to_string(),
        status,
        completed,
        total,
    }
}

#[test]
fn determines_every_stage_row_from_spec() {
    // 1. not_reifu
    let s = determine_stage(&StageInput {
        has_reifu_config: false,
        status: None,
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::NotReifu);
    assert_eq!(s.action, NextActionKind::InitReifu);

    // 2. no_git
    let st_no_git = make_status(RunnerStatus {
        git_repo: false,
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_no_git),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::NoGit);
    assert_eq!(s.action, NextActionKind::GitInit);

    // 3. running
    let st_ok = make_status(RunnerStatus {
        git_repo: true,
        phases: vec!["01_foundation".to_string()],
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_ok),
        is_running: true,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Running);
    assert_eq!(s.action, NextActionKind::CancelRun);

    // 4a. blocked via runner.blocked
    let st_blocked_flag = make_status(RunnerStatus {
        git_repo: true,
        blocked: true,
        phases: vec!["01_foundation".to_string()],
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_blocked_flag),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Blocked);
    assert_eq!(s.action, NextActionKind::ResumeRun);
    assert!(s.resume_recommended);

    // 4b. blocked via latest_run.status = blocked / failed
    for status_kind in [PhaseStatus::Blocked, PhaseStatus::Failed] {
        let st_run_err = make_status(RunnerStatus {
            git_repo: true,
            phases: vec!["01_foundation".to_string()],
            latest_run: Some(make_run(status_kind, 0, 1)),
            ..Default::default()
        });
        let s = determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&st_run_err),
            is_running: false,
        })
        .unwrap();
        assert_eq!(s.stage, Stage::Blocked);
        assert!(s.resume_recommended);
    }

    // 5. design_pending
    let st_no_phases = make_status(RunnerStatus {
        git_repo: true,
        phases: vec![],
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_no_phases),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::DesignPending);
    assert_eq!(s.action, NextActionKind::StartPhase0);

    // 6. uncommitted
    let st_dirty = make_status(RunnerStatus {
        git_repo: true,
        git_dirty: true,
        phases: vec!["01_foundation".to_string()],
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_dirty),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Uncommitted);
    assert_eq!(s.action, NextActionKind::CommitDesign);

    // 7a. ready (no latest_run)
    let st_ready_fresh = make_status(RunnerStatus {
        git_repo: true,
        phases: vec!["01_foundation".to_string(), "02_launch".to_string()],
        latest_run: None,
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_ready_fresh),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Ready);
    assert_eq!(s.action, NextActionKind::StartRun);
    assert!(!s.resume_recommended);

    // 7b. ready (interrupted run with in-progress PhaseStatus)
    for in_prog in [
        PhaseStatus::Pending,
        PhaseStatus::Implementing,
        PhaseStatus::Implemented,
        PhaseStatus::Reviewing,
    ] {
        let st_partial = make_status(RunnerStatus {
            git_repo: true,
            phases: vec!["01_foundation".to_string(), "02_launch".to_string()],
            latest_run: Some(make_run(in_prog, 1, 2)),
            ..Default::default()
        });
        let s = determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&st_partial),
            is_running: false,
        })
        .unwrap();
        assert_eq!(s.stage, Stage::Ready);
        assert!(s.resume_recommended);
    }

    // 7c. ready (latest_run has total == 0, status == pending -> NOT done)
    let st_zero_total = make_status(RunnerStatus {
        git_repo: true,
        phases: vec!["01_foundation".to_string()],
        latest_run: Some(make_run(PhaseStatus::Pending, 0, 0)),
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_zero_total),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Ready);
    assert!(!s.resume_recommended);

    // 8. done
    let st_done = make_status(RunnerStatus {
        git_repo: true,
        phases: vec!["01_foundation".to_string(), "02_launch".to_string()],
        latest_run: Some(make_run(PhaseStatus::Completed, 2, 2)),
        ..Default::default()
    });
    let s = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&st_done),
        is_running: false,
    })
    .unwrap();
    assert_eq!(s.stage, Stage::Done);
    assert_eq!(s.action, NextActionKind::StartAddFeature);
    assert!(!s.resume_recommended);
}

#[test]
fn enforces_priority_order_when_multiple_conditions_overlap() {
    let all_flags = make_status(RunnerStatus {
        blocked: true,
        git_repo: false,
        git_dirty: true,
        phases: vec![],
        agents: vec![],
        pending_phases: Some(vec!["02_new".into()]),
        latest_run: Some(make_run(PhaseStatus::Failed, 0, 2)),
    });

    // not_reifu > no_git > running > blocked > design_pending > uncommitted > ready > done
    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: false,
            status: Some(&all_flags),
            is_running: true,
        })
        .unwrap()
        .stage,
        Stage::NotReifu
    );

    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&all_flags),
            is_running: true,
        })
        .unwrap()
        .stage,
        Stage::NoGit
    );

    let mut with_git = all_flags.clone();
    with_git.runner.git_repo = true;
    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&with_git),
            is_running: true,
        })
        .unwrap()
        .stage,
        Stage::Running
    );

    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&with_git),
            is_running: false,
        })
        .unwrap()
        .stage,
        Stage::Blocked
    );

    // blocked を外すと design_pending が uncommitted より優先
    let mut no_block = with_git.clone();
    no_block.runner.blocked = false;
    no_block.runner.latest_run = Some(make_run(PhaseStatus::Completed, 2, 2));
    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&no_block),
            is_running: false,
        })
        .unwrap()
        .stage,
        Stage::DesignPending
    );

    // 新しいフェーズがあっても uncommitted が ready より優先
    let mut with_phases = no_block.clone();
    with_phases.runner.phases = vec!["01_foundation".into(), "02_new".into()];
    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&with_phases),
            is_running: false,
        })
        .unwrap()
        .stage,
        Stage::Uncommitted
    );

    // has_reifu_config = true かつ status = None かつ !is_running -> None
    assert_eq!(
        determine_stage(&StageInput {
            has_reifu_config: true,
            status: None,
            is_running: false,
        }),
        None
    );
}

#[test]
fn completed_run_is_ready_only_when_known_pending_phases_exist() {
    for (pending_phases, expected) in [
        (
            Some(vec!["05_x_clipboard".into(), "06_new".into()]),
            Stage::Ready,
        ),
        (Some(vec![]), Stage::Done),
        (None, Stage::Done),
    ] {
        let status = make_status(RunnerStatus {
            git_repo: true,
            phases: vec![
                "01_foundation".into(),
                "05_x_clipboard".into(),
                "06_new".into(),
            ],
            latest_run: Some(make_run(PhaseStatus::Completed, 1, 1)),
            pending_phases,
            ..Default::default()
        });
        let result = determine_stage(&StageInput {
            has_reifu_config: true,
            status: Some(&status),
            is_running: false,
        })
        .unwrap();
        assert_eq!(result.stage, expected);
        assert!(!result.resume_recommended);
        if expected == Stage::Ready {
            assert_eq!(result.action, NextActionKind::StartRun);
            assert_eq!(result.description, "新しいフェーズ: 05_x_clipboard、06_new");
        } else {
            assert_eq!(result.action, NextActionKind::StartAddFeature);
        }
    }
}

#[test]
fn treats_empty_pending_phases_with_unblocked_runner_as_done_even_after_failed_run() {
    for run_status in [PhaseStatus::Failed, PhaseStatus::Blocked] {
        // 完了台帳が空（pending_phases: Some([])）かつ blocked: false かつ clean -> Done
        let status = make_status(RunnerStatus {
            git_repo: true,
            blocked: false,
            git_dirty: false,
            phases: vec!["01_foundation".into()],
            pending_phases: Some(vec![]),
            latest_run: Some(make_run(run_status, 0, 1)),
            ..Default::default()
        });
        assert_eq!(
            determine_stage(&StageInput {
                has_reifu_config: true,
                status: Some(&status),
                is_running: false,
            })
            .unwrap()
            .stage,
            Stage::Done
        );

        // 未コミットの変更があれば Uncommitted
        let mut dirty = status.clone();
        dirty.runner.git_dirty = true;
        assert_eq!(
            determine_stage(&StageInput {
                has_reifu_config: true,
                status: Some(&dirty),
                is_running: false,
            })
            .unwrap()
            .stage,
            Stage::Uncommitted
        );

        // runner.blocked = true なら Blocked のまま
        let mut blocked = status.clone();
        blocked.runner.blocked = true;
        assert_eq!(
            determine_stage(&StageInput {
                has_reifu_config: true,
                status: Some(&blocked),
                is_running: false,
            })
            .unwrap()
            .stage,
            Stage::Blocked
        );

        // pending_phases がない（不明）なら従来どおり Blocked
        let mut unknown_pending = status;
        unknown_pending.runner.pending_phases = None;
        assert_eq!(
            determine_stage(&StageInput {
                has_reifu_config: true,
                status: Some(&unknown_pending),
                is_running: false,
            })
            .unwrap()
            .stage,
            Stage::Blocked
        );
    }
}
