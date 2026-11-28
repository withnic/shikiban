import { expect, it } from "vitest";
import { buildCommitRows, DEFAULT_COMMIT_MESSAGE, validCommitMessage } from "./commit_dialog";

it("builds rows for the Git status list and shows both paths of a rename", () => {
  expect(buildCommitRows([])).toEqual([]);
  expect(buildCommitRows([
    { status: "??", path: "docs/設計 メモ.md", orig_path: null },
    { status: "R ", path: "new.md", orig_path: "old.md" },
  ])).toEqual([["??", "docs/設計 メモ.md"], ["R ", "old.md → new.md"]]);
});

it("uses the default message and validates edited messages", () => {
  expect(DEFAULT_COMMIT_MESSAGE).toBe("docs: add design and phases");
  expect(validCommitMessage(DEFAULT_COMMIT_MESSAGE)).toBe(true);
  expect(validCommitMessage("概要\n\n詳細")).toBe(true);
  expect(validCommitMessage("😀".repeat(2000))).toBe(true);
  expect(validCommitMessage("😀".repeat(2001))).toBe(false);
  expect(validCommitMessage("   ")).toBe(false);
  expect(validCommitMessage("text\0")).toBe(false);
});
