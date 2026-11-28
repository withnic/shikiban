import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export type LauncherKind = "windows_terminal" | "console";

export interface GeneralConfig {
  reifu_path: string;
  git_path: string;
  launcher: LauncherKind;
  workspace_dirs: string[];
}

export interface TreeConfig {
  hidden: string[];
}

export interface PromptsConfig {
  phase0: string;
  add_feature: string;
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
}

export interface ProjectListItem {
  path: string;
  name: string;
  registered: boolean;
  missing: boolean;
  last_opened_at: string | null;
}

export interface ProjectListResponse {
  projects: ProjectListItem[];
  selected: string | null;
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
  | "reifu_bad_output"
  | "busy"
  | "timeout"
  | "storage_failed";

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

export async function addProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("add_project", { path });
}

export async function removeProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("remove_project", { path });
}

export async function selectProject(path: string): Promise<ProjectListResponse> {
  return invoke<ProjectListResponse>("select_project", { path });
}
