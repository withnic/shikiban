import type { AgentDef, AgentLimit } from "./api";

/** reifu が残した利用の上限（アカウントごとなので、最後に読んだ値を全プロジェクトで使う）。 */
let latest: Record<string, AgentLimit> = {};
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | null = null;

const WEEKDAYS = ["日", "月", "火", "水", "木", "金", "土"];

/** `reifu status --json` の `agent_limits` を覚える（ない＝上限中のエージェントはない）。 */
export function setAgentLimits(limits: Record<string, AgentLimit> | null | undefined): void {
  latest = { ...(limits ?? {}) };
  notify();
}

/** 上限を解除したエージェントを、読み直す前に外す。 */
export function forgetAgentLimit(agent: string): void {
  if (!(agent in latest)) return;
  const { [agent]: _removed, ...rest } = latest;
  latest = rest;
  notify();
}

export function agentLimits(): Readonly<Record<string, AgentLimit>> {
  return latest;
}

/** 上限が変わったときと 1 分ごと（残り時間の更新・復帰）に呼ばれる。戻り値で登録を外す。 */
export function onAgentLimitsChanged(listener: () => void): () => void {
  listeners.add(listener);
  timer ??= setInterval(notify, 60_000);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && timer !== null) {
      clearInterval(timer);
      timer = null;
    }
  };
}

function notify(): void {
  for (const listener of [...listeners]) listener();
}

/** shikiban の設定のエージェントを reifu の名前に直す（Antigravity は `agy`）。 */
export function reifuAgentName(agent: Pick<AgentDef, "id" | "command">): string {
  const program = agent.command[0]?.split(/[\\/]/).pop()?.replace(/\.(exe|cmd|bat)$/i, "").toLowerCase();
  if (agent.id === "antigravity" || program === "agy") return "agy";
  return agent.id;
}

/** 今も上限中なら、その記録。復帰の時刻を過ぎたものは上限中にしない。 */
export function activeLimit(
  limits: Readonly<Record<string, AgentLimit>>,
  agent: string,
  now: Date = new Date(),
): AgentLimit | null {
  const limit = limits[agent];
  if (limit === undefined) return null;
  if (limit.until == null) return limit;
  const until = Date.parse(limit.until);
  return Number.isNaN(until) || until > now.getTime() ? limit : null;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

/** 残り時間と復帰する時刻。24 時間を超えるときは曜日付きの日時にする。 */
export function describeLimit(limit: AgentLimit, now: Date = new Date()): string {
  if (limit.until == null) return "上限中・復帰する時刻は不明";
  const until = new Date(limit.until);
  if (Number.isNaN(until.getTime())) return "上限中・復帰する時刻は不明";
  const minutes = Math.max(1, Math.ceil((until.getTime() - now.getTime()) / 60_000));
  const clock = `${until.getHours()}:${pad(until.getMinutes())}`;
  if (minutes > 24 * 60) {
    const days = Math.floor(minutes / (24 * 60));
    const hours = Math.floor((minutes % (24 * 60)) / 60);
    const date = `${until.getMonth() + 1}/${until.getDate()}（${WEEKDAYS[until.getDay()]}）${clock}`;
    return `上限中・あと ${days}日 ${hours}時間、${date} に復帰`;
  }
  const left = `${Math.floor(minutes / 60)}:${pad(minutes % 60)}`;
  return `上限中・あと ${left}、${clock} に復帰`;
}

/** 選択肢の名前。上限中なら残り時間を付ける。 */
export function agentLabel(name: string, limit: AgentLimit | null, now: Date = new Date()): string {
  return limit === null ? name : `${name}（${describeLimit(limit, now)}）`;
}

/** 上限中のエージェントを選んでいるときに出す理由。 */
export function limitBlocker(name: string, limit: AgentLimit, now: Date = new Date()): string {
  const detail = describeLimit(limit, now).replace(/^上限中・/, "");
  return `${name} は利用の上限中です（${detail}）。別のエージェントを選ぶか、復帰を待ってください。課金でリセットしたときは「上限を解除」を押してください。`;
}

export function clearLimitConfirmation(name: string): string {
  return `${name} の上限を解除します。課金でリセットしたときや、復帰する時刻を読み違えたときに使ってください。まだ上限中なら、ランは同じところで止まります。`;
}
