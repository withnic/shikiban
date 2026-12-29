use std::fs;
use std::path::Path;
use std::process::Command;

use shikiban_core::path_policy::{normalize_path_key, FsProbe};
use shikiban_core::state::ProjectListItem;
use shikiban_infra::fs::{relocate_bare_project_path, OsFsProbe};
use shikiban_infra::worktree::{
    discover_group_worktrees, enrich_project_list, inspect_worktree,
    resolve_non_base_worktree_base_branch, select_base_worktree_key, MAX_GIT_META_FILE_BYTES,
};
use tempfile::tempdir;

fn git(cwd: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "NUL")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed in {:?}:\nstdout: {}\nstderr: {}",
        args,
        cwd,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn canon(path: &Path) -> String {
    OsFsProbe
        .canonicalize(path.to_str().unwrap())
        .expect("canonicalize")
}

fn make_item(path: &str, registered: bool) -> ProjectListItem {
    ProjectListItem {
        preset: None,
        path: path.to_string(),
        name: path.to_string(),
        registered,
        missing: false,
        last_opened_at: registered.then(|| "2026-12-29T00:00:00Z".to_string()),
        group_key: None,
        group_name: None,
        branch: None,
        is_base: false,
    }
}

fn setup_bare_repo(hub: &Path) {
    let bare = hub.join(".bare");
    fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);

    let main_wt = hub.join("main");
    git(
        &bare,
        &["worktree", "add", main_wt.to_str().unwrap(), "-b", "main"],
    );
    fs::write(main_wt.join(".reifu.jsonc"), "{}\n").unwrap();
    git(&main_wt, &["add", "-A"]);
    git(&main_wt, &["commit", "-m", "init main"]);

    let feat_wt = hub.join("worktrees").join("feat-a");
    fs::create_dir_all(hub.join("worktrees")).unwrap();
    git(
        &bare,
        &[
            "worktree",
            "add",
            "-b",
            "feat-a",
            feat_wt.to_str().unwrap(),
            "main",
        ],
    );
    fs::write(feat_wt.join(".reifu.jsonc"), "{}\n").unwrap();
    fs::write(feat_wt.join("feat.txt"), "feat\n").unwrap();
    git(&feat_wt, &["add", "-A"]);
    git(&feat_wt, &["commit", "-m", "init feat-a"]);
}

#[test]
fn detects_bare_worktree_group_and_base_from_single_entry() {
    let tmp = tempdir().unwrap();
    let hub = tmp.path().join("myhub");
    setup_bare_repo(&hub);

    let bare_canon = canon(&hub.join(".bare"));
    let main_canon = canon(&hub.join("main"));
    let feat_canon = canon(&hub.join("worktrees").join("feat-a"));

    // main のみ登録しても feat-a が仲間として追加される
    let enriched = enrich_project_list(vec![make_item(&main_canon, true)], &OsFsProbe);
    assert_eq!(enriched.len(), 2);

    let main_item = enriched.iter().find(|i| i.path == main_canon).unwrap();
    assert_eq!(
        main_item.group_key.as_deref(),
        Some(normalize_path_key(&bare_canon).as_str())
    );
    assert_eq!(main_item.group_name.as_deref(), Some("myhub"));
    assert_eq!(main_item.branch.as_deref(), Some("main"));
    assert!(main_item.is_base);
    assert!(main_item.registered);

    let feat_item = enriched.iter().find(|i| i.path == feat_canon).unwrap();
    assert_eq!(feat_item.group_key, main_item.group_key);
    assert_eq!(feat_item.group_name.as_deref(), Some("myhub"));
    assert_eq!(feat_item.branch.as_deref(), Some("feat-a"));
    assert!(!feat_item.is_base);
    assert!(!feat_item.registered);

    // 基準との差を調べる際の基準ブランチ名
    assert_eq!(resolve_non_base_worktree_base_branch(&main_canon), None);
    assert_eq!(
        resolve_non_base_worktree_base_branch(&feat_canon).as_deref(),
        Some("main")
    );
}

#[test]
fn detects_standard_repo_group_from_linked_worktree_only() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("myrepo");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    fs::write(repo.join(".reifu.jsonc"), "{}\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "init"]);

    let wt = tmp.path().join("myrepo-wt");
    git(
        &repo,
        &["worktree", "add", "-b", "topic", wt.to_str().unwrap()],
    );
    fs::write(wt.join(".reifu.jsonc"), "{}\n").unwrap();

    let repo_canon = canon(&repo);
    let wt_canon = canon(&wt);
    let dot_git_canon = canon(&repo.join(".git"));

    // リンク先ワークツリーだけを種にしても元のリポジトリが見つかる
    let enriched = enrich_project_list(vec![make_item(&wt_canon, true)], &OsFsProbe);
    assert_eq!(enriched.len(), 2);

    let main_item = enriched.iter().find(|i| i.path == repo_canon).unwrap();
    assert_eq!(
        main_item.group_key.as_deref(),
        Some(normalize_path_key(&dot_git_canon).as_str())
    );
    assert_eq!(main_item.group_name.as_deref(), Some("myrepo"));
    assert_eq!(main_item.branch.as_deref(), Some("main"));
    assert!(main_item.is_base);

    let wt_item = enriched.iter().find(|i| i.path == wt_canon).unwrap();
    assert_eq!(wt_item.group_key, main_item.group_key);
    assert_eq!(wt_item.group_name.as_deref(), Some("myrepo"));
    assert_eq!(wt_item.branch.as_deref(), Some("topic"));
    assert!(!wt_item.is_base);
}

#[test]
fn selects_base_by_main_then_master_then_main_worktree_then_path() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("order");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-b", "dev"]);
    fs::write(repo.join(".reifu.jsonc"), "{}\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "init"]);

    let wt_a = tmp.path().join("wt-a");
    let wt_b = tmp.path().join("wt-b");
    git(
        &repo,
        &["worktree", "add", "-b", "alpha", wt_a.to_str().unwrap()],
    );
    git(
        &repo,
        &["worktree", "add", "-b", "beta", wt_b.to_str().unwrap()],
    );
    fs::write(wt_a.join(".reifu.jsonc"), "{}\n").unwrap();
    fs::write(wt_b.join(".reifu.jsonc"), "{}\n").unwrap();

    // main も master もないので、元のフォルダー（is_main_worktree）が基準
    let members = discover_group_worktrees(&repo.join(".git"));
    assert_eq!(members.len(), 3);
    let refs: Vec<_> = members.iter().collect();
    assert_eq!(
        select_base_worktree_key(&refs).as_deref(),
        Some(normalize_path_key(&canon(&repo)).as_str())
    );

    // master ブランチを wt-b にチェックアウトすると master が優先
    git(&wt_b, &["checkout", "-b", "master"]);
    let members = discover_group_worktrees(&repo.join(".git"));
    let refs: Vec<_> = members.iter().collect();
    assert_eq!(
        select_base_worktree_key(&refs).as_deref(),
        Some(normalize_path_key(&canon(&wt_b)).as_str())
    );

    // main ブランチを wt-a にチェックアウトすると main が最優先
    git(&wt_a, &["checkout", "-b", "main"]);
    let members = discover_group_worktrees(&repo.join(".git"));
    let refs: Vec<_> = members.iter().collect();
    assert_eq!(
        select_base_worktree_key(&refs).as_deref(),
        Some(normalize_path_key(&canon(&wt_a)).as_str())
    );
}

#[test]
fn detached_head_reports_none_branch() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("detached");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    fs::write(repo.join(".reifu.jsonc"), "{}\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "init"]);

    let wt = tmp.path().join("detached-wt");
    git(
        &repo,
        &["worktree", "add", "--detach", wt.to_str().unwrap(), "HEAD"],
    );
    fs::write(wt.join(".reifu.jsonc"), "{}\n").unwrap();

    let wt_canon = canon(&wt);
    let info = inspect_worktree(&wt_canon).expect("inspect detached worktree");
    assert_eq!(info.branch, None);

    let enriched = enrich_project_list(vec![make_item(&canon(&repo), true)], &OsFsProbe);
    let wt_item = enriched.iter().find(|i| i.path == wt_canon).unwrap();
    assert_eq!(wt_item.branch, None);
    assert!(!wt_item.is_base);
}

#[test]
fn rejects_non_reciprocal_junction_missing_config_oversized_and_corrupt_metadata() {
    let tmp = tempdir().unwrap();
    let hub = tmp.path().join("safe");
    setup_bare_repo(&hub);
    let bare = hub.join(".bare");
    let main_canon = canon(&hub.join("main"));
    let feat_canon = canon(&hub.join("worktrees").join("feat-a"));

    // 1. 指し返していない `.git` ファイル
    let fake_wt = hub.join("worktrees").join("spoofed");
    fs::create_dir_all(&fake_wt).unwrap();
    fs::write(fake_wt.join(".reifu.jsonc"), "{}\n").unwrap();
    fs::write(fake_wt.join(".git"), "gitdir: C:/nonexistent/other\n").unwrap();
    let spoof_meta = bare.join("worktrees").join("spoofed");
    fs::create_dir_all(&spoof_meta).unwrap();
    fs::write(spoof_meta.join("commondir"), "../..\n").unwrap();
    fs::write(spoof_meta.join("HEAD"), "ref: refs/heads/spoofed\n").unwrap();
    fs::write(
        spoof_meta.join("gitdir"),
        format!(
            "{}\n",
            fake_wt.join(".git").to_str().unwrap().replace('\\', "/")
        ),
    )
    .unwrap();

    // 2. `.reifu.jsonc` のないワークツリー
    let no_cfg_wt = hub.join("worktrees").join("no-cfg");
    git(
        &bare,
        &[
            "worktree",
            "add",
            "-b",
            "no-cfg",
            no_cfg_wt.to_str().unwrap(),
            "main",
        ],
    );
    fs::remove_file(no_cfg_wt.join(".reifu.jsonc")).unwrap();

    // 3. ジャンクション経由のワークツリー
    let real_target = tmp.path().join("real-junc-target");
    fs::create_dir_all(&real_target).unwrap();
    fs::write(real_target.join(".reifu.jsonc"), "{}\n").unwrap();
    let junc_wt = hub.join("worktrees").join("junc-wt");
    junction::create(&real_target, &junc_wt).unwrap();
    let junc_meta = bare.join("worktrees").join("junc-wt");
    fs::create_dir_all(&junc_meta).unwrap();
    fs::write(junc_meta.join("commondir"), "../..\n").unwrap();
    fs::write(junc_meta.join("HEAD"), "ref: refs/heads/junc\n").unwrap();
    fs::write(
        junc_meta.join("gitdir"),
        format!(
            "{}\n",
            junc_wt.join(".git").to_str().unwrap().replace('\\', "/")
        ),
    )
    .unwrap();
    fs::write(
        real_target.join(".git"),
        format!(
            "gitdir: {}\n",
            junc_meta.to_str().unwrap().replace('\\', "/")
        ),
    )
    .unwrap();

    // 4. 64 KiB 超の gitdir ファイル
    let huge_meta = bare.join("worktrees").join("huge");
    fs::create_dir_all(&huge_meta).unwrap();
    fs::write(huge_meta.join("commondir"), "../..\n").unwrap();
    fs::write(
        huge_meta.join("gitdir"),
        "a".repeat(MAX_GIT_META_FILE_BYTES as usize + 10),
    )
    .unwrap();

    // 5. 壊れた commondir / 不正 UTF-8 gitdir
    let corrupt_wt = hub.join("worktrees").join("corrupt");
    fs::create_dir_all(&corrupt_wt).unwrap();
    fs::write(corrupt_wt.join(".reifu.jsonc"), "{}\n").unwrap();
    fs::write(corrupt_wt.join(".git"), "not a gitdir pointer\n").unwrap();
    let corrupt_meta = bare.join("worktrees").join("corrupt");
    fs::create_dir_all(&corrupt_meta).unwrap();
    fs::write(corrupt_meta.join("gitdir"), [0xff, 0xfe, 0xfd]).unwrap();
    fs::write(corrupt_meta.join("commondir"), "\\\\server\\share\\x\n").unwrap();

    // 正常な main / feat-a だけが残り、他の壊れた項目は安全にスキップされる
    let non_git = tmp.path().join("plain-dir");
    fs::create_dir_all(&non_git).unwrap();
    let non_git_canon = canon(&non_git);

    let enriched = enrich_project_list(
        vec![
            make_item(&main_canon, true),
            make_item(&canon(&corrupt_wt), false),
            make_item(&non_git_canon, false),
        ],
        &OsFsProbe,
    );
    let paths: Vec<&str> = enriched.iter().map(|i| i.path.as_str()).collect();
    assert!(paths.contains(&main_canon.as_str()));
    assert!(paths.contains(&feat_canon.as_str()));
    assert!(paths.contains(&non_git_canon.as_str()));
    assert!(!paths.iter().any(|p| p.contains("spoofed")));
    assert!(!paths.iter().any(|p| p.contains("no-cfg")));
    assert!(!paths.iter().any(|p| p.contains("junc-wt")));
    assert!(!paths.iter().any(|p| p.contains("real-junc-target")));
    assert!(!paths.iter().any(|p| p.contains("huge")));

    // 壊れた項目と非 git 項目はグループ情報なしのまま 1 行で残る
    let plain_item = enriched.iter().find(|i| i.path == non_git_canon).unwrap();
    assert_eq!(plain_item.group_key, None);
    assert_eq!(plain_item.group_name, None);
    assert_eq!(plain_item.branch, None);
    assert!(!plain_item.is_base);

    // 64 KiB 超の .git ファイルを持つワークツリーも inspect_worktree が None を返す
    let huge_wt = tmp.path().join("huge-wt");
    fs::create_dir_all(&huge_wt).unwrap();
    fs::write(
        huge_wt.join(".git"),
        format!(
            "gitdir: {}\n",
            "x".repeat(MAX_GIT_META_FILE_BYTES as usize + 1)
        ),
    )
    .unwrap();
    assert_eq!(inspect_worktree(&canon(&huge_wt)), None);
}

#[test]
fn relocate_bare_project_path_redirects_deleted_worktree_to_default() {
    let tmp = tempdir().unwrap();
    let hub = tmp.path().join("myhub");
    setup_bare_repo(&hub);
    let main_canon = canon(&hub.join("main"));
    let gone_under_worktrees = hub
        .join("worktrees")
        .join("deleted-wt")
        .to_str()
        .unwrap()
        .to_string();
    let gone_under_hub = hub.join("deleted-direct").to_str().unwrap().to_string();

    assert_eq!(
        relocate_bare_project_path(&gone_under_worktrees).as_deref(),
        Some(main_canon.as_str())
    );
    assert_eq!(
        relocate_bare_project_path(&gone_under_hub).as_deref(),
        Some(main_canon.as_str())
    );
    // 存在するワークツリーは付け替えない
    assert_eq!(
        relocate_bare_project_path(&canon(&hub.join("worktrees").join("feat-a"))),
        None
    );
    // .bare のない通常の消えたフォルダーは付け替えない
    assert_eq!(
        relocate_bare_project_path(tmp.path().join("other").join("gone").to_str().unwrap()),
        None
    );
}
