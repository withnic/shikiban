import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

export type LauncherKind = "windows_terminal" | "console";
export type PromptKind = "phase0" | "add_feature" | "investigate" | "resolve_merge";
export type LaunchMode = "windows_terminal" | "console" | "detached_gui";

export interface GeneralConfig {
  reifu_path: string;
  git_path: string;
  launcher: LauncherKind;
  workspace_dirs: string[];
  /** 詳細を表示する（プロモード、仕様 019）。オフのときはファイルツリーを出さない。 */
  show_details: boolean;
}

export interface TreeConfig {
  hidden: string[];
}

export interface PromptsConfig {
  phase0: string;
  add_feature: string;
  investigate: string;
}

export interface AgentDef {
  id: string;
  name: string;
  command: string[];
  prompt_args: string[];
  enabled: boolean;
}

export interface EditorDef {
  id: string;
  name: string;
  command: string[];
  enabled: boolean;
}

export interface Config {
  version: number;
  general: GeneralConfig;
  tree: TreeConfig;
  prompts: PromptsConfig;
  agents: AgentDef[];
  editors: EditorDef[];
}

export interface ConfigResponse {
  config: Config;
  config_error: string | null;
  state_warning: string | null;
  config_path: string;
  default_agent: string;
  new_defaults: NewDefaults;
  run_defaults: RunDefaults;
  reifu_available: boolean;
}

export interface NewDefaults {
  parent: string;
  preset: string;
  /** 011 から保存した（利用者が選んだ）プリセットか。ない古い値は使わない。 */
  preset_chosen?: boolean;
  agent: string;
}

/** 設計のコミットで出す、Phase 0 で決めたプリセット（011）。 */
export interface PresetRecommendation {
  current: string | null;
  recommended: string;
}
export interface PresetApplyResult {
  report: {
    preset: string;
    previous: string | null;
    changed: boolean;
    files: string[];
    skipped: string[];
    synced: boolean;
    backup_path?: string;
  };
  missing_tools: MissingPresetTool[];
}
export const presetRecommendation = (project: string) =>
  invoke<PresetRecommendation | null>("preset_recommendation", { project });
export const presetApply = (project: string, preset: string) =>
  invoke<PresetApplyResult>("preset_apply", { project, preset });

export interface Preset {
  name: string;
  source: string;
}

export type SetupRequest =
  | { kind: "new"; parent: string; name: string; preset: string; allow_nested_repo?: boolean }
  | { kind: "init"; dir: string; preset: string; allow_nested_repo?: boolean };

export interface SetupReport {
  root: string;
  preset: string;
  files: string[];
  changed_paths: string[];
  warnings: string[];
}

export interface SetupPreview {
  report: SetupReport;
  parent_repo: string | null;
  missing_tools?: MissingPresetTool[];
}

export interface SetupResult {
  projects: ProjectListResponse;
  report: SetupReport;
  git_error: UiError | null;
  workspace_error?: UiError | null;
  new_defaults: NewDefaults;
}

export interface GitStatusEntry {
  status: string;
  path: string;
  orig_path: string | null;
}

export const listPresets = () => invoke<Preset[]>("list_presets");
export const checkSetupTarget = (request: SetupRequest) => invoke<void>("check_setup_target", { request });
export const previewSetup = (request: SetupRequest) => invoke<SetupPreview>("preview_setup", { request });
export const applySetup = ({ add_workspace, ...request }: SetupRequest & { add_workspace?: boolean }) =>
  invoke<SetupResult>("apply_setup", { request, addWorkspace: add_workspace });
export const gitInit = (project: string) => invoke<void>("git_init", { project });
export const commitPreview = (project: string) => invoke<GitStatusEntry[]>("commit_preview", { project });
export const commitApply = (project: string, message: string) => invoke<void>("commit_apply", { project, message });
export const setDefaultAgent = (agentId: string) => invoke<void>("set_default_agent", { agentId });

export interface ProjectListItem {
  preset?: string;
  path: string;
  name: string;
  registered: boolean;
  missing: boolean;
  last_opened_at: string | null;
  group_key?: string | null;
  group_name?: string | null;
  branch?: string | null;
  is_base?: boolean;
}

export interface ProjectListResponse {
  projects: ProjectListItem[];
  selected: string | null;
}

export interface LaunchResult {
  name: string;
  cwd: string;
  mode: LaunchMode;
}

export interface DirEntry {
  name: string;
  path: string;
  is_dir: boolean;
  is_link: boolean;
  outside_root: boolean;
}

export interface DirListing {
  dir: string;
  entries: DirEntry[];
  truncated: number;
}

export type Stage =
  | "not_reifu"
  | "no_git"
  | "running"
  | "blocked"
  | "design_pending"
  | "uncommitted"
  | "ready"
  | "done";

export type NextActionKind =
  | "init_reifu"
  | "git_init"
  | "cancel_run"
  | "resume_run"
  | "start_phase0"
  | "commit_design"
  | "start_run"
  | "start_add_feature";

export type PhaseStatus =
  | "pending"
  | "implementing"
  | "implemented"
  | "reviewing"
  | "completed"
  | "failed"
  | "blocked"
  | "other";

export type LinkAction = "check" | "repair" | "force";

export interface LinkReport {
  target: string;
  status: string;
  mode: string | null;
}

export interface TargetReport {
  path: string;
  status: string;
}

export interface AgentStatus {
  name: string;
  available: boolean;
  is_custom: boolean;
  executable: string | null;
}

export interface RunSummary {
  run_id: string;
  started_at: string;
  updated_at: string;
  status: PhaseStatus;
  completed: number;
  total: number;
}

export interface RunnerStatus {
  blocked: boolean;
  git_repo: boolean;
  git_dirty: boolean;
  phases: string[];
  agents: AgentStatus[];
  latest_run: RunSummary | null;
  pending_phases?: string[] | null;
}

export interface AgentLimit {
  detected_at: string;
  until?: string | null;
  message: string;
}

export interface StatusReport {
  root: string;
  env: string | null;
  state_missing: boolean;
  has_issues: boolean;
  links: LinkReport[];
  skills: LinkReport[];
  targets: Record<string, TargetReport>;
  runner: RunnerStatus;
  /** 利用の上限中のエージェント（reifu 016）。 */
  agent_limits?: Record<string, AgentLimit>;
}

export interface SyncReport {
  root: string;
  dry_run: boolean;
  state_missing: boolean;
  changed_paths: string[];
  warnings: string[];
  targets: Record<string, TargetReport>;
  skills: LinkReport[];
}

export interface LinkCommandReport {
  root: string;
  mode: string;
  check: boolean;
  has_issues: boolean;
  links: LinkReport[];
  skills: LinkReport[];
}

export interface StageInfo {
  stage: Stage;
  label: string;
  description: string;
  action: NextActionKind;
  action_label: string;
  resume_recommended: boolean;
}

export interface ProjectStatusResponse {
  project: string;
  has_reifu_config: boolean;
  reifu_available: boolean;
  git_available: boolean;
  status: StatusReport | null;
  stage: StageInfo | null;
  status_error: UiError | null;
}

export type ErrorCode =
  | "config_invalid"
  | "path_invalid"
  | "path_outside_root"
  | "name_invalid"
  | "project_exists"
  | "project_limit_reached"
  | "prompt_unsupported"
  | "command_not_found"
  | "unsafe_argument"
  | "launch_failed"
  | "reifu_not_found"
  | "git_not_found"
  | "reifu_failed"
  | "git_failed"
  | "nested_repo_unconfirmed"
  | "reifu_bad_output"
  | "busy"
  | "timeout"
  | "storage_failed"
  | "setup_failed"
  | "cancelled"
  | "chat_unavailable";

export interface UiError {
  code: ErrorCode;
  message: string;
}

export function isUiError(value: unknown): value is UiError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const obj = value as Record<string, unknown>;
  return typeof obj["code"] === "string" && typeof obj["message"] === "string";
}

export async function getConfig(): Promise<ConfigResponse> {
  return invoke<ConfigResponse>("get_config");
}

export async function listProjects(): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("list_projects");
}

export async function pickProjectFolder(): Promise<string | null> {
  const result = await open({
    directory: true,
    multiple: false,
    title: "プロジェクトフォルダーを選択",
  });
  return typeof result === "string" ? result : null;
}

/** Phase 0 に添える資料を選ぶ（複数可）。キャンセルなら空。 */
export async function pickReferenceFiles(): Promise<string[]> {
  const result = await open({ directory: false, multiple: true, title: "Phase 0 に添える資料を選択" });
  if (result === null) return [];
  return Array.isArray(result) ? result : [result];
}

/** 資料を `docs/references/` にコピーし、プロジェクトからの相対パスを返す（015 §3.2）。 */
export async function addPhase0References(project: string, paths: readonly string[]): Promise<string[]> {
  return invoke<string[]>("add_phase0_references", { project, paths });
}

export type ProjectCommandStep = "start" | "run" | "package";

/** `.reifu.jsonc` の `Start`・`Run`・`Package`（016 §3.1）。 */
export interface ProjectCommand {
  step: ProjectCommandStep;
  label: string;
  command: string;
  ready: boolean;
  reason: string | null;
}

export async function projectCommands(project: string): Promise<ProjectCommand[]> {
  return invoke<ProjectCommand[]>("project_commands", { project });
}

/** step だけを渡し、コマンドは shikiban が `.reifu.jsonc` から読み直す（016 §3.2）。 */
export async function runProjectCommand(project: string, step: ProjectCommandStep): Promise<LaunchResult> {
  return invoke<LaunchResult>("run_project_command", { project, step });
}

/** 作ったインストーラーの情報（021 §3.1）。絶対パスは含めない。 */
export interface ProjectInstaller {
  name: string;
  modified_ms: number | null;
}

export async function projectInstaller(project: string): Promise<ProjectInstaller | null> {
  return invoke<ProjectInstaller | null>("project_installer", { project });
}

/** 最新のインストーラーをエクスプローラーで選択した状態で開き、ファイル名を返す（021 §3.2）。 */
export async function openProjectInstallerFolder(project: string): Promise<string> {
  return invoke<string>("open_project_installer_folder", { project });
}

/** 作ったアプリのアイコン（017）。 */
export interface AppIcon {
  data_url: string;
  width: number;
  height: number;
}

/** `icon` も `problem` もなければ、まだアイコンがない。 */
export interface ProjectIcon {
  icon: AppIcon | null;
  problem: string | null;
}

/** ts-electron のプロジェクトなら今のアイコン、ほかは null。 */
export async function projectIcon(project: string): Promise<ProjectIcon | null> {
  return invoke<ProjectIcon | null>("project_icon", { project });
}

export async function pickIconFile(): Promise<string | null> {
  const result = await open({
    directory: false,
    multiple: false,
    title: "アイコンの画像を選択",
    filters: [{ name: "PNG の画像", extensions: ["png"] }],
  });
  return typeof result === "string" ? result : null;
}

/** 画像を確かめてから `build/icon.png` に置き換える（017 §3.2）。 */
export async function replaceAppIcon(project: string, path: string): Promise<AppIcon> {
  return invoke<AppIcon>("replace_app_icon", { project, path });
}

export async function addProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("add_project", { path });
}

export async function removeProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("remove_project", { path });
}

export async function selectProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("select_project", { path });
}

export interface CreateFeatureWorktreeResult {
  path: string;
  branch: string | null;
  warning: string | null;
}

export async function createFeatureWorktree(
  project: string,
  name: string,
): Promise<CreateFeatureWorktreeResult> {
  return invoke<CreateFeatureWorktreeResult>("create_feature_worktree", { project, name });
}

export interface WorktreeMergePreview {
  head: string;
  branch: string;
  base_branch: string;
  base_path: string;
  commits: string[];
  ahead: number;
  behind: number;
  conflicts: string[];
}

export interface MergeWorktreeResult {
  fast_forward: boolean;
  branch: string;
  base_branch: string;
  base_path: string;
}

export interface WorktreeRemovalPreview {
  path: string;
  branch: string | null;
  ignored: string[];
  ignored_total: number;
}

export interface RemoveWorktreeResult {
  projects: ProjectListResponse;
  removed_path: string;
  base_path: string;
}

export async function previewWorktreeMerge(project: string): Promise<WorktreeMergePreview> {
  return invoke<WorktreeMergePreview>("preview_worktree_merge", { project });
}

export async function mergeWorktree(
  project: string,
  expectedHead: string,
): Promise<MergeWorktreeResult> {
  return invoke<MergeWorktreeResult>("merge_worktree", { project, expectedHead });
}

export async function previewWorktreeRemoval(project: string): Promise<WorktreeRemovalPreview> {
  return invoke<WorktreeRemovalPreview>("preview_worktree_removal", { project });
}

export async function removeWorktree(project: string): Promise<RemoveWorktreeResult> {
  return invoke<RemoveWorktreeResult>("remove_worktree", { project });
}

export async function launchAgent(
  agentId: string,
  dir?: string,
  prompt?: PromptKind,
  investigationProject?: string,
): Promise<LaunchResult> {
  const payload: Record<string, unknown> = { agentId };
  if (dir !== undefined) {
    payload["dir"] = dir;
  }
  if (prompt !== undefined) {
    payload["prompt"] = prompt;
  }
  if (investigationProject !== undefined) payload["investigationProject"] = investigationProject;
  return invoke<LaunchResult>("launch_agent", payload);
}

export async function openInEditor(editorId: string): Promise<LaunchResult> {
  return invoke<LaunchResult>("open_in_editor", { editorId });
}

export async function listDir(dir: string): Promise<DirListing> {
  return invoke<DirListing>("list_dir", { dir });
}

export async function getProjectStatus(): Promise<ProjectStatusResponse> {
  return invoke<ProjectStatusResponse>("get_project_status");
}

export type PhaseLedgerStatus = "completed" | "pending" | "other";

export interface PhaseListEntry {
  name: string;
  status: PhaseLedgerStatus;
  at?: string;
}

export interface WorktreeDiff {
  base_branch: string;
  ahead: number;
  behind: number;
  dirty: boolean;
}

export interface ProjectOverview {
  project: string;
  stage: Stage;
  stage_label: string;
  completed: number;
  total: number;
  phases: PhaseListEntry[];
  worktree?: WorktreeDiff | null;
  /** 最後のコミットの日時（UNIX 秒）。 */
  last_commit_at?: number | null;
}

export interface RunningProcessItem {
  project: string;
  command: string;
  progress: string;
  started_at: string;
  elapsed_ms: number;
  canceling: boolean;
  phase: string | null;
  phase_index: number | null;
  phase_total: number | null;
  step: string | null;
  agent: string | null;
}

export async function getProjectOverview(project: string): Promise<ProjectOverview> {
  return invoke<ProjectOverview>("get_project_overview", { project });
}

export async function listRunning(): Promise<RunningProcessItem[]> {
  return invoke<RunningProcessItem[]>("list_running");
}

export type DocCategory = "specs" | "design";

export interface ProjectDocItem {
  path: string;
  category: DocCategory;
  title: string;
  checked: number;
  total: number;
}

export interface ProjectDocsListing {
  project: string;
  docs: ProjectDocItem[];
  default_doc: string | null;
}

export async function listProjectDocs(activePhase?: string | null): Promise<ProjectDocsListing> {
  return invoke<ProjectDocsListing>(
    "list_project_docs",
    activePhase ? { activePhase } : {},
  );
}

export async function readProjectDoc(path: string): Promise<string> {
  return invoke<string>("read_project_doc", { path });
}

export async function reifuSync(apply: boolean): Promise<SyncReport> {
  return invoke<SyncReport>("reifu_sync", { apply });
}

export async function reifuLink(mode: LinkAction): Promise<LinkCommandReport> {
  return invoke<LinkCommandReport>("reifu_link", { mode });
}

export interface RunDefaults {
  implementer: string;
  reviewer: string;
  no_review: boolean;
  notify: boolean;
}

export interface RunOptions {
  implementer: string;
  reviewer: string | null;
  no_review: boolean;
  resume: boolean;
  allow_dirty: boolean;
  notify: boolean;
  /** 1 回の制限時間（分）。null は .reifu.jsonc の workflow.step_timeout。 */
  timeout_minutes?: number | null;
  /** 指定したフェーズから（--from）、または そのフェーズだけ（--phase）動かす（仕様 020）。 */
  phase?: { name: string; only: boolean } | null;
}

export interface RunUpdate {
  project: string;
  running: boolean;
  progress: {
    phases: [string, string][];
    phase: string | null;
    phase_index: number;
    phase_total: number;
    step: string | null;
    agent: string | null;
    gate_command?: string | null;
    gate_attempt?: number | null;
    elapsed_ms: number;
    last_heartbeat: string | null;
    logs: string[];
    secret_scan?: SecretScanFailure | null;
    result: "planned" | "completed" | "blocked" | "failed" | "canceled" | "timed_out" | null;
    error: string | null;
    implementer?: string;
    reviewer?: string;
    /** レビューなしのラン。進み具合の図からレビューを外す。 */
    no_review?: boolean;
  };
}

export interface SettingsInput {
  general: GeneralConfig;
  tree: TreeConfig;
  enabled_agents: string[];
  enabled_editors: string[];
}

export interface SecretScanFailure {
  run_id: string;
  phase: string;
}

export interface RunRecovery {
  run_id: string;
  phase: string;
  report: string | null;
  trust_codex?: boolean;
  /** 時間切れから再開するときの制限時間（分）。 */
  timeout_minutes?: number | null;
  /** 再開の前に信頼を登録するエージェント（reifu 018）。 */
  trust_agents?: string[];
}

export interface ScanReport {
  range: string | null;
  commits: number;
  findings: {
    path: string | null;
    line: number | null;
    commit: string | null;
    rule: string;
    masked: string;
    severity: string;
  }[];
}

export type Investigation =
  | { cause: "network" | "codex_trust"; recovery: RunRecovery }
  | { cause: "agent_trust"; recovery: RunRecovery; agents: string[] }
  | { cause: "usage_limit"; phase: string; agent: string; until: string | null }
  | { cause: "timeout"; recovery: RunRecovery; timeout: string | null }
  | { cause: "gate_failed"; phase: string; command: string | null; attempts: number }
  | { cause: "secrets"; phase: string; scan: ScanReport }
  | { cause: "agent_report"; phase: string; kind: string; error: string | null }
  | { cause: "unknown"; phase: string | null; report: string | null };

export type CodexTrust = "trusted" | "untrusted" | "unknown";
export const codexTrustStatus = (project: string) =>
  invoke<CodexTrust | null>("reifu_codex_trust_status", { project });
export const trustCodex = (project: string) =>
  invoke<void>("reifu_trust_codex", { project });
/** エージェントのプロジェクトの信頼（reifu 018）。 */
export type AgentTrust = "trusted" | "untrusted" | "unknown" | "not_required";
export interface TrustResult {
  agent: string;
  trust: AgentTrust;
  changed: boolean;
  config_path?: string;
  backup_path?: string;
  error?: string;
}
/** `status --json` の `trust`。古い reifu では null。 */
export const agentTrustStatus = (project: string) =>
  invoke<Record<string, AgentTrust> | null>("reifu_agent_trust_status", { project });
/** 失敗したエージェントがあれば、成功したものは登録したまま、理由を付けて reject する。 */
export const trustAgents = (project: string, agents: string[]) =>
  invoke<{ agents: TrustResult[] }>("reifu_trust_agents", { project, agents });
/** 利用の上限を解除する（課金でリセットしたときなど）。 */
export const clearAgentLimit = (agent: string) => invoke<void>("reifu_clear_limit", { agent });
export const onCodexTrustWarning = (callback: (message: string) => void) =>
  listen<string>("codex-trust-warning", ({ payload }) => callback(payload));

export type RunStartResult =
  | "started"
  | "confirm_network"
  | "confirm_codex_trust"
  | { confirm_trust: { agents: string[] } };
export const startRun = (project: string, options?: RunOptions, network?: "enable" | "keep_disabled", recovery?: RunRecovery, trustPromptHandled?: boolean) =>
  invoke<RunStartResult>("reifu_run_start", { project, options, network, recovery, trustPromptHandled });

export const investigateRun = (project: string, secretScan?: SecretScanFailure | null) =>
  invoke<Investigation>("reifu_investigate", { project, secretScan });

export const scanUnpushed = (project: string) =>
  invoke<ScanReport>("reifu_scan_unpushed", { project });
export const cancelRun = (project: string) => invoke<void>("reifu_run_cancel", { project });
export const cancelRunsAndExit = () => invoke<void>("reifu_cancel_and_exit");
export const saveConfig = (settings: SettingsInput) => invoke<ConfigResponse>("save_config", { settings });
export const reloadConfig = () => invoke<ConfigResponse>("reload_config");
export const openConfigFile = () => invoke<void>("open_config_file");


export const onRunUpdated = (callback: (update: RunUpdate) => void) =>
  listen<RunUpdate>("reifu-run-event", ({ payload }) => callback(payload));
export const onRunWarning = (callback: (error: UiError) => void) =>
  listen<UiError>("reifu-run-warning", ({ payload }) => callback(payload));
export const onRunCloseRequested = (callback: () => void) => listen("reifu-confirm-close", callback);
export const onConfigChanged = (callback: (response: ConfigResponse) => void) =>
  listen<ConfigResponse>("config-changed", ({ payload }) => callback(payload));

export interface ExecutableDetection {
  kind: "reifu" | "git" | "agent" | "editor";
  id: string;
  name: string;
  status: "found" | "not_found";
  path: string | null;
  source: "config" | "path" | "known" | null;
}

export const detectExecutables = () => invoke<void>("detect_executables");
export const onExecutablesDetected = (callback: (results: ExecutableDetection[]) => void) =>
  listen<ExecutableDetection[]>("executables-detected", ({ payload }) => callback(payload));

export type SetupItemId =
  | "git"
  | "git_identity"
  | "reifu"
  | "agent_claude"
  | "agent_codex"
  | "agent_antigravity"
  | "agent_gemini"
  | "rust"
  | "go"
  | "node_js"
  | "windows_terminal";

export type SetupRequirement = "required" | "required_any_agent" | "optional";

export type SetupItemStatus = "ok" | "missing" | "installing" | "queued" | "failed" | "unavailable";

export interface MissingPresetTool {
  id: SetupItemId;
  label: string;
}

export interface SetupItemState {
  id: SetupItemId;
  label: string;
  requirement: SetupRequirement;
  status: SetupItemStatus;
  path: string | null;
  detail: string | null;
  reason: string | null;
  presets: string[];
  enabled: boolean;
}

export interface SetupCheckReport {
  reifu_version?: string | null;
  reifu_update_required?: boolean;
  items: SetupItemState[];
  has_missing_required: boolean;
  has_enabled_agent: boolean;
  winget_available: boolean;
  npm_available: boolean;
  background_installer_notice?: string | null;
  git_identity_name: string | null;
  git_identity_email: string | null;
}

export interface SetupStateEvent {
  installing_item: SetupItemId | null;
  revision: number;
  queue: SetupItemId[];
  progress: Partial<Record<SetupItemId, { started_at_ms: number; last_line: string | null }>>;
  logs: SetupLogEvent[];
  cancelling: boolean;
  finished: boolean;
  failed: boolean;
  report: SetupCheckReport;
}

export interface SetupLogEvent {
  revision: number;
  item: SetupItemId;
  line: string;
}

export const setupGetStatus = () => invoke<SetupStateEvent | null>("setup_get_status");
export const setupCheck = () => invoke<SetupStateEvent>("setup_check");
export const setupInstallItem = (item: SetupItemId) =>
  invoke<void>("setup_install_item", { item });
export const setupInstallRequired = () => invoke<void>("setup_install_required");
export const setupCancelInstall = () => invoke<boolean>("setup_cancel_install");
export const setupCancelQueued = (item: SetupItemId) =>
  invoke<boolean>("setup_cancel_queued", { item });
export const setupSetGitIdentity = (name: string, email: string) =>
  invoke<SetupStateEvent>("setup_set_git_identity", { name, email });
export const setupLaunchAgent = (agentId: string) =>
  invoke<LaunchResult>("setup_launch_agent", { agentId });

export const onSetupChecked = (callback: (report: SetupCheckReport) => void) =>
  listen<SetupCheckReport>("setup-checked", ({ payload }) => callback(payload));
export const onSetupState = (callback: (event: SetupStateEvent) => void) =>
  listen<SetupStateEvent>("setup-state", ({ payload }) => callback(payload));
export const onSetupLog = (callback: (event: SetupLogEvent) => void) =>
  listen<SetupLogEvent>("setup-log", ({ payload }) => callback(payload));

export type UpdateProduct = "reifu" | "shikiban";

export interface UpdateNotice {
  current: string;
  version: string;
  required?: boolean;
}

export interface UpdateNotices {
  reifu: UpdateNotice | null;
  shikiban: UpdateNotice | null;
}

export const getUpdateNotices = (): Promise<UpdateNotices> => invoke("get_update_notices");
export const checkShikibanUpdate = (): Promise<void> => invoke("check_shikiban_update");
export const onUpdatesChanged = (handle: () => void): Promise<() => void> =>
  listen("updates-changed", handle);
export const skipUpdate = (product: UpdateProduct, version: string): Promise<void> =>
  invoke("skip_update", { product, version });
export const applyUpdate = (product: UpdateProduct, version: string): Promise<string> =>
  invoke("apply_update", { product, version });

export type ChatAgent = "codex" | "claude" | "antigravity";

export type ChatEventKind = "delta" | "tool" | "notice" | "done" | "error" | "canceled";

export interface ChatSendResult {
  turn: number;
}

export interface ChatEvent {
  project: string;
  agent: ChatAgent;
  turn: number;
  kind: ChatEventKind;
  text: string;
}

export const chatSend = (
  project: string,
  agent: ChatAgent,
  message: string,
  allowEdit: boolean,
): Promise<ChatSendResult> =>
  invoke<ChatSendResult>("chat_send", { project, agent, message, allowEdit });

export const chatCancel = (project: string, agent: ChatAgent): Promise<void> =>
  invoke<void>("chat_cancel", { project, agent });

export const chatReset = (project: string, agent: ChatAgent): Promise<void> =>
  invoke<void>("chat_reset", { project, agent });

export const onChatEvent = (callback: (event: ChatEvent) => void): Promise<() => void> =>
  listen<ChatEvent>("chat-event", ({ payload }) => callback(payload));
