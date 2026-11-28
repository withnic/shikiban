import { describe, expect, it } from "vitest";
import type { DirListing } from "./api";
import {
  type TreeStateStore,
  applyDirListing,
  clearDirLoading,
  clearProjectTreeListings,
  getOrCreateProjectTreeState,
  isCyclicExpansion,
  isDirExpanded,
  markDirError,
  markDirLoading,
  toggleDirExpanded,
} from "./tree";

function sampleListing(dir: string): DirListing {
  return {
    dir,
    entries: [
      {
        name: "src",
        path: `${dir}\\src`,
        is_dir: true,
        is_link: false,
        outside_root: false,
      },
      {
        name: "README.md",
        path: `${dir}\\README.md`,
        is_dir: false,
        is_link: false,
        outside_root: false,
      },
    ],
    truncated: 0,
  };
}

describe("tree state", () => {
  it("keeps expansion state independently per project", () => {
    const store: TreeStateStore = new Map();
    const stateA = getOrCreateProjectTreeState(store, "C:\\Projects\\AppA");
    const stateB = getOrCreateProjectTreeState(store, "C:\\Projects\\AppB");

    const res = toggleDirExpanded(stateA, "C:\\Projects\\AppA\\src");
    expect(res).toEqual({ expanded: true, shouldLoad: true });
    expect(isDirExpanded(stateA, "c:\\projects\\appa\\src\\")).toBe(true);
    expect(isDirExpanded(stateB, "C:\\Projects\\AppA\\src")).toBe(false);

    // 同じプロジェクトを大文字小文字違いで取得しても同じ状態が返る
    const stateAAgain = getOrCreateProjectTreeState(store, "c:/projects/appa/");
    expect(isDirExpanded(stateAAgain, "C:\\Projects\\AppA\\src")).toBe(true);
  });

  it("loads lazily only on first expand and collapses without reloading", () => {
    const store: TreeStateStore = new Map();
    const state = getOrCreateProjectTreeState(store, "C:\\Projects\\App");
    const dir = "C:\\Projects\\App\\src";

    // 初回展開 -> 読み込み必要
    expect(toggleDirExpanded(state, dir)).toEqual({ expanded: true, shouldLoad: true });

    // 読み込み中にもう一度トグル（閉じる）-> 読み込み不要
    markDirLoading(state, dir);
    expect(toggleDirExpanded(state, dir)).toEqual({ expanded: false, shouldLoad: false });

    // 読み込み中に再展開 -> 二重読み込みしない
    expect(toggleDirExpanded(state, dir)).toEqual({ expanded: true, shouldLoad: false });

    // 結果反映後に閉じて再展開 -> キャッシュがあるので再読み込み不要
    applyDirListing(state, sampleListing(dir));
    expect(toggleDirExpanded(state, dir)).toEqual({ expanded: false, shouldLoad: false });
    expect(toggleDirExpanded(state, dir)).toEqual({ expanded: true, shouldLoad: false });
  });

  it("records errors and clears listings while preserving expanded folders on refresh", () => {
    const store: TreeStateStore = new Map();
    const state = getOrCreateProjectTreeState(store, "C:\\Projects\\App");
    const dir = "C:\\Projects\\App\\src";

    toggleDirExpanded(state, dir);
    markDirLoading(state, dir);
    markDirError(state, dir, "読み取り失敗");
    expect(state.loading.size).toBe(0);
    expect(state.errors.size).toBe(1);

    applyDirListing(state, sampleListing(dir));
    expect(state.errors.size).toBe(0);
    expect(state.listings.size).toBe(1);

    clearProjectTreeListings(state);
    expect(state.listings.size).toBe(0);
    expect(isDirExpanded(state, dir)).toBe(true);
    expect(state.generation).toBe(1);
  });

  it("keys in-project link listings by requestedDir so loading completes properly", () => {
    const store: TreeStateStore = new Map();
    const state = getOrCreateProjectTreeState(store, "C:\\Projects\\App");
    const linkDir = "C:\\Projects\\App\\link_to_alpha";
    const canonicalTarget = "C:\\Projects\\App\\alpha";

    markDirLoading(state, linkDir);
    applyDirListing(state, sampleListing(canonicalTarget), linkDir);

    expect(state.loading.size).toBe(0);
    expect(state.listings.has("c:\\projects\\app\\link_to_alpha")).toBe(true);
    expect(state.listings.get("c:\\projects\\app\\link_to_alpha")?.dir).toBe(canonicalTarget);

    markDirLoading(state, canonicalTarget);
    clearDirLoading(state, canonicalTarget);
    expect(state.loading.size).toBe(0);
  });

  it("detects cyclic directory expansion via entry path or canonical listing dir", () => {
    const ancestors = new Set<string>(["c:\\projects\\app", "c:\\projects\\app\\a"]);

    // プロジェクトルート自身を指す循環リンク
    expect(isCyclicExpansion(ancestors, "C:\\Projects\\App\\loop", "C:\\Projects\\App")).toBe(true);
    // すでに祖先にあるディレクトリへ戻る循環リンク
    expect(isCyclicExpansion(ancestors, "C:\\Projects\\App\\a\\back", "C:\\Projects\\App\\A")).toBe(
      true,
    );
    // 非循環のサブディレクトリ
    expect(
      isCyclicExpansion(ancestors, "C:\\Projects\\App\\a\\sub", "C:\\Projects\\App\\a\\sub"),
    ).toBe(false);
  });
});
