import type { ProjectListItem, ProjectOverview, RunningProcessItem } from "./api";

export const RUNNING_POLL_INTERVAL_MS = 3_000;
export const OVERVIEW_FOCUS_COOLDOWN_MS = 30_000;
export const MAX_CONCURRENT_OVERVIEWS = 4;

export interface PollerClock {
  now(): number;
  setInterval(fn: () => void, ms: number): unknown;
  clearInterval(handle: unknown): void;
}

export const browserClock: PollerClock = {
  now: () => Date.now(),
  setInterval: (fn, ms) => window.setInterval(fn, ms),
  clearInterval: (handle) => window.clearInterval(handle as number),
};

export type ProjectOverviewState =
  | { status: "loading"; overview: ProjectOverview | null }
  | { status: "ready"; overview: ProjectOverview }
  | { status: "error"; overview: ProjectOverview | null; error: string };

export interface DashboardPollerOptions {
  fetchOverview: (project: string) => Promise<ProjectOverview>;
  fetchRunning: () => Promise<RunningProcessItem[]>;
  normalizeKey: (path: string) => string;
  formatError: (err: unknown) => string;
  onChange: () => void;
  clock?: PollerClock;
}

export class DashboardPoller {
  private readonly fetchOverview: (project: string) => Promise<ProjectOverview>;
  private readonly fetchRunning: () => Promise<RunningProcessItem[]>;
  private readonly normalizeKey: (path: string) => string;
  private readonly formatError: (err: unknown) => string;
  private readonly onChange: () => void;
  private readonly clock: PollerClock;

  private readonly trackedPaths = new Map<string, string>();
  private readonly overviews = new Map<string, ProjectOverviewState>();
  private running = new Map<string, RunningProcessItem>();

  private intervalHandle: unknown = null;
  private visible = false;
  private disposed = false;
  private psInFlight = false;
  private lastAllOverviewsAt: number | null = null;

  private readonly queue: string[] = [];
  private readonly queuedKeys = new Set<string>();
  private readonly inFlightKeys = new Set<string>();
  private readonly pendingRerunKeys = new Set<string>();

  constructor(options: DashboardPollerOptions) {
    this.fetchOverview = options.fetchOverview;
    this.fetchRunning = options.fetchRunning;
    this.normalizeKey = options.normalizeKey;
    this.formatError = options.formatError;
    this.onChange = options.onChange;
    this.clock = options.clock ?? browserClock;
  }

  getOverviews(): ReadonlyMap<string, ProjectOverviewState> {
    return this.overviews;
  }

  getRunning(): ReadonlyMap<string, RunningProcessItem> {
    return this.running;
  }

  setVisible(visible: boolean): void {
    if (this.disposed) return;
    if (this.visible === visible) return;
    this.visible = visible;
    if (visible) {
      this.intervalHandle = this.clock.setInterval(() => {
        void this.pollRunning();
      }, RUNNING_POLL_INTERVAL_MS);
      void this.pollRunning();
    } else if (this.intervalHandle !== null) {
      this.clock.clearInterval(this.intervalHandle);
      this.intervalHandle = null;
    }
  }

  setProjects(projects: readonly ProjectListItem[]): void {
    if (this.disposed) return;
    const next = new Map<string, string>();
    for (const p of projects) {
      if (!p.missing) {
        next.set(this.normalizeKey(p.path), p.path);
      }
    }

    let changed = next.size !== this.trackedPaths.size;
    if (!changed) {
      for (const key of next.keys()) {
        if (!this.trackedPaths.has(key)) {
          changed = true;
          break;
        }
      }
    }

    for (const key of Array.from(this.trackedPaths.keys())) {
      if (!next.has(key)) {
        this.trackedPaths.delete(key);
        this.overviews.delete(key);
        this.running.delete(key);
        this.queuedKeys.delete(key);
        this.pendingRerunKeys.delete(key);
      }
    }
    for (const [key, path] of next) {
      this.trackedPaths.set(key, path);
    }

    if (changed || this.lastAllOverviewsAt === null) {
      this.refreshAllOverviews();
    }
  }

  onWindowFocus(): void {
    if (this.disposed) return;
    if (this.visible) {
      void this.pollRunning();
    }
    const now = this.clock.now();
    if (
      this.lastAllOverviewsAt === null ||
      now - this.lastAllOverviewsAt >= OVERVIEW_FOCUS_COOLDOWN_MS
    ) {
      this.refreshAllOverviews();
    }
  }

  onRunFinished(projectPath: string): void {
    if (this.disposed) return;
    this.refreshProject(projectPath);
    void this.pollRunning();
  }

  refreshProject(projectPath: string): void {
    if (this.disposed) return;
    const key = this.normalizeKey(projectPath);
    if (!this.trackedPaths.has(key)) return;
    this.enqueueKey(key);
    this.drainQueue();
  }

  async pollRunning(): Promise<void> {
    if (this.disposed || this.psInFlight) return;
    this.psInFlight = true;
    try {
      const items = await this.fetchRunning();
      if (this.disposed) return;
      const next = new Map<string, RunningProcessItem>();
      for (const item of items) {
        next.set(this.normalizeKey(item.project), item);
      }
      const finishedPaths: string[] = [];
      for (const [prevKey, prevItem] of this.running) {
        if (!next.has(prevKey)) {
          finishedPaths.push(prevItem.project);
        }
      }
      // 変化がなければ描き直さない（描き直すと文字の選択が外れる）。
      const changed = JSON.stringify([...next]) !== JSON.stringify([...this.running]);
      this.running = next;
      for (const path of finishedPaths) {
        this.refreshProject(path);
      }
      if (changed) this.onChange();
    } catch {
      // Keep previous running snapshot on error.
    } finally {
      this.psInFlight = false;
    }
  }

  dispose(): void {
    this.disposed = true;
    if (this.intervalHandle !== null) {
      this.clock.clearInterval(this.intervalHandle);
      this.intervalHandle = null;
    }
    this.visible = false;
  }

  private refreshAllOverviews(): void {
    this.lastAllOverviewsAt = this.clock.now();
    for (const key of this.trackedPaths.keys()) {
      this.enqueueKey(key);
    }
    this.drainQueue();
  }

  private enqueueKey(key: string): void {
    if (this.inFlightKeys.has(key)) {
      this.pendingRerunKeys.add(key);
      return;
    }
    if (this.queuedKeys.has(key)) {
      return;
    }
    this.queuedKeys.add(key);
    this.queue.push(key);
    if (!this.overviews.has(key)) {
      this.overviews.set(key, { status: "loading", overview: null });
    }
  }

  private drainQueue(): void {
    while (this.inFlightKeys.size < MAX_CONCURRENT_OVERVIEWS && this.queue.length > 0) {
      const key = this.queue.shift()!;
      if (!this.queuedKeys.delete(key)) {
        continue;
      }
      const path = this.trackedPaths.get(key);
      if (path === undefined) {
        continue;
      }
      this.inFlightKeys.add(key);
      const prevOverview = this.overviews.get(key)?.overview ?? null;
      this.overviews.set(key, { status: "loading", overview: prevOverview });
      this.onChange();

      void this.fetchOverview(path)
        .then((overview) => {
          if (this.disposed || !this.trackedPaths.has(key)) return;
          this.overviews.set(key, { status: "ready", overview });
        })
        .catch((err: unknown) => {
          if (this.disposed || !this.trackedPaths.has(key)) return;
          const existing = this.overviews.get(key)?.overview ?? null;
          this.overviews.set(key, {
            status: "error",
            overview: existing,
            error: this.formatError(err),
          });
        })
        .finally(() => {
          this.inFlightKeys.delete(key);
          if (this.disposed) return;
          if (this.pendingRerunKeys.delete(key) && this.trackedPaths.has(key)) {
            this.enqueueKey(key);
          }
          this.onChange();
          this.drainQueue();
        });
    }
  }
}
