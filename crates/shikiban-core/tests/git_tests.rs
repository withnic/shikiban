use shikiban_core::error::ErrorCode;
use shikiban_core::git::{
    args_add_all, args_commit, args_init, args_rev_list_left_right_count, args_rev_parse_head,
    args_show_ref_branch, args_status_porcelain, build_git_args, parse_porcelain_z,
    parse_rev_list_left_right_count, validate_branch_ref_name, validate_commit_message, GitOp,
    RevListCounts, MAX_COMMIT_MESSAGE_LEN,
};

#[test]
fn builds_allowed_git_arguments() {
    assert_eq!(args_init(), vec!["init"]);
    assert_eq!(
        args_status_porcelain(),
        vec!["status", "--porcelain=v1", "-z", "--untracked-files=all"]
    );
    assert_eq!(args_rev_parse_head(), vec!["rev-parse", "--verify", "HEAD"]);
    assert_eq!(
        args_rev_list_left_right_count("main").unwrap(),
        vec![
            "rev-list",
            "--left-right",
            "--count",
            "refs/heads/main...HEAD"
        ]
    );
    assert_eq!(
        args_rev_list_left_right_count("release/v1.0").unwrap(),
        vec![
            "rev-list",
            "--left-right",
            "--count",
            "refs/heads/release/v1.0...HEAD"
        ]
    );
    assert_eq!(
        args_show_ref_branch("feat-1").unwrap(),
        vec!["show-ref", "--verify", "--quiet", "refs/heads/feat-1"]
    );
    assert_eq!(
        args_show_ref_branch("-bad").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
    assert_eq!(args_add_all(), vec!["add", "-A"]);
    assert_eq!(
        args_commit("docs: add design and phases").unwrap(),
        vec!["commit", "-m", "docs: add design and phases"]
    );
}

#[test]
fn validates_commit_messages() {
    assert!(validate_commit_message("a").is_ok());
    assert!(validate_commit_message("docs: add design\n\n- phase 1 & \"quote\"").is_ok());
    assert!(validate_commit_message(&"あ".repeat(MAX_COMMIT_MESSAGE_LEN)).is_ok());

    assert_eq!(
        validate_commit_message("").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_commit_message("   \n\t  ").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_commit_message(&"a".repeat(MAX_COMMIT_MESSAGE_LEN + 1))
            .unwrap_err()
            .code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_commit_message("hello\0world").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
}

#[test]
fn validates_branch_ref_names_and_parses_rev_list_counts() {
    assert!(validate_branch_ref_name("main").is_ok());
    assert!(validate_branch_ref_name("feature/my_branch-1.0").is_ok());

    for bad in [
        "",
        "-main",
        "--help",
        "/main",
        "main/",
        "main.",
        "main.lock",
        "a..b",
        "a b",
        "a~1",
        "a^2",
        "a:b",
        "a?b",
        "a*b",
        "a[b",
        "a\\b",
        "a\0b",
        "a\nb",
    ] {
        assert_eq!(
            args_rev_list_left_right_count(bad).unwrap_err().code,
            ErrorCode::UnsafeArgument,
            "must reject branch name: {bad:?}"
        );
    }

    assert_eq!(
        parse_rev_list_left_right_count("2\t5\n").unwrap(),
        RevListCounts {
            ahead: 5,
            behind: 2
        }
    );
    assert_eq!(
        parse_rev_list_left_right_count("0 0").unwrap(),
        RevListCounts {
            ahead: 0,
            behind: 0
        }
    );
    for bad in ["", "1", "1 2 3", "a 2", "1 b", "-1 2"] {
        assert_eq!(
            parse_rev_list_left_right_count(bad).unwrap_err().code,
            ErrorCode::GitFailed,
            "must reject rev-list output: {bad:?}"
        );
    }
}

#[test]
fn parses_porcelain_z_with_spaces_japanese_and_renames() {
    assert!(parse_porcelain_z("").unwrap().is_empty());

    let sample = concat!(
        "?? docs/設計 メモ.md\0",
        " M src/main file.rs\0",
        "R  docs/新しい 名前.md\0docs/古い 名前.md\0",
        "C  copy target.txt\0orig source.txt\0",
        "A  prompts/phases/01_foundation.md\0",
    );

    let entries = parse_porcelain_z(sample).expect("parse porcelain -z");
    assert_eq!(entries.len(), 5);

    assert_eq!(entries[0].status, "??");
    assert_eq!(entries[0].index_status, '?');
    assert_eq!(entries[0].worktree_status, '?');
    assert_eq!(entries[0].path, "docs/設計 メモ.md");
    assert_eq!(entries[0].orig_path, None);

    assert_eq!(entries[1].status, " M");
    assert_eq!(entries[1].path, "src/main file.rs");
    assert_eq!(entries[1].orig_path, None);

    assert_eq!(entries[2].status, "R ");
    assert_eq!(entries[2].path, "docs/新しい 名前.md");
    assert_eq!(entries[2].orig_path.as_deref(), Some("docs/古い 名前.md"));

    assert_eq!(entries[3].status, "C ");
    assert_eq!(entries[3].path, "copy target.txt");
    assert_eq!(entries[3].orig_path.as_deref(), Some("orig source.txt"));

    assert_eq!(entries[4].status, "A ");
    assert_eq!(entries[4].path, "prompts/phases/01_foundation.md");
}

#[test]
fn rejects_malformed_porcelain_z_records() {
    assert_eq!(
        parse_porcelain_z("bad\0").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        parse_porcelain_z("R  new_only.txt\0").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        parse_porcelain_z("?? a.txt\0\0?? b.txt\0")
            .unwrap_err()
            .code,
        ErrorCode::GitFailed
    );
    // 2 バイト UTF-8 文字の後ろに空白が来ても ASCII ステータスとして誤解釈しない
    assert_eq!(
        parse_porcelain_z("é a.txt\0").unwrap_err().code,
        ErrorCode::GitFailed
    );
    // 制御文字ステータスも拒否する
    assert_eq!(
        parse_porcelain_z("\x01M a.txt\0").unwrap_err().code,
        ErrorCode::GitFailed
    );
}

/// セキュリティテスト: `core::git` が `init` / `status` / `rev-parse` / `rev-list` / `add` / `commit` 以外の
/// 操作（`push` / `reset` / `checkout` / `clean` 等）を組み立てる手段を公開していないことを固定する。
#[test]
fn security_core_git_public_api_only_allows_safe_subcommands() {
    // 1. GitOp の全バリアントを網羅マッチで固定する（新しいバリアントが追加されたらコンパイルエラー）
    let all_ops = [
        GitOp::Init,
        GitOp::StatusPorcelain,
        GitOp::RevParseHead,
        GitOp::RevListLeftRightCount {
            base_branch: "main".to_string(),
        },
        GitOp::ShowRefBranch {
            branch: "feat-1".to_string(),
        },
        GitOp::AddAll,
        GitOp::Commit {
            message: "test".to_string(),
        },
    ];
    let allowed_subcmds = [
        "init",
        "status",
        "rev-parse",
        "rev-list",
        "show-ref",
        "add",
        "commit",
    ];
    for op in &all_ops {
        let subcmd = match op {
            GitOp::Init => "init",
            GitOp::StatusPorcelain => "status",
            GitOp::RevParseHead => "rev-parse",
            GitOp::RevListLeftRightCount { .. } => "rev-list",
            GitOp::ShowRefBranch { .. } => "show-ref",
            GitOp::AddAll => "add",
            GitOp::Commit { .. } => "commit",
        };
        let args = build_git_args(op).expect("build safe git args");
        assert_eq!(args[0], subcmd);
        assert!(allowed_subcmds.contains(&args[0].as_str()));
    }

    // 2. git.rs の公開関数一覧をソースレベルで固定する
    let source = include_str!("../src/git.rs");
    let pub_fns: Vec<String> = source
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("pub fn "))
        .filter_map(|rest| rest.split('(').next())
        .map(ToString::to_string)
        .collect();

    assert_eq!(
        pub_fns,
        vec![
            "validate_commit_message",
            "build_git_args",
            "validate_branch_ref_name",
            "args_rev_list_left_right_count",
            "parse_rev_list_left_right_count",
            "args_show_ref_branch",
            "args_init",
            "args_status_porcelain",
            "args_rev_parse_head",
            "args_add_all",
            "args_commit",
            "parse_porcelain_z",
        ],
        "core::git の公開関数一覧が変わりました。破壊的・外部影響 Git 操作を追加しないでください"
    );
}
