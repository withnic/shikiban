import { describe, expect, it } from "vitest";
import type { ErrorCode } from "./api";
import { ERROR_LABELS, formatError } from "./toast";

describe("toast error formatting", () => {
  it("formats structured UiError with Japanese label and detail", () => {
    const res = formatError({
      code: "path_invalid",
      message: "UNC パスは使用できません",
    });
    expect(res.code).toBe("path_invalid");
    expect(res.title).toBe("無効なパスです");
    expect(res.text).toBe("無効なパスです: UNC パスは使用できません");
  });

  it("avoids duplicating title when message equals title", () => {
    const res = formatError({
      code: "busy",
      message: ERROR_LABELS.busy,
    });
    expect(res.text).toBe(ERROR_LABELS.busy);
  });

  it("has Japanese labels for every documented ErrorCode", () => {
    const allCodes: ErrorCode[] = [
      "config_invalid",
      "path_invalid",
      "path_outside_root",
      "name_invalid",
      "project_exists",
      "project_limit_reached",
      "prompt_unsupported",
      "command_not_found",
      "unsafe_argument",
      "launch_failed",
      "reifu_not_found",
      "git_not_found",
      "reifu_failed",
      "git_failed",
      "reifu_bad_output",
      "busy",
      "timeout",
      "storage_failed",
      "chat_unavailable",
    ];
    for (const code of allCodes) {
      expect(ERROR_LABELS[code].length).toBeGreaterThan(0);
    }
  });

  it("handles unknown Error and string rejections gracefully", () => {
    const fromErr = formatError(new Error("boom"));
    expect(fromErr.code).toBe("unknown");
    expect(fromErr.text).toContain("boom");

    const fromStr = formatError("失敗しました");
    expect(fromStr.code).toBe("unknown");
    expect(fromStr.text).toContain("失敗しました");

    const fromNull = formatError(null);
    expect(fromNull.code).toBe("unknown");
    expect(fromNull.text).toBe("予期しないエラーが発生しました");
  });

  it("handles unknown error codes and Object.prototype keys safely", () => {
    const proto = formatError({ code: "toString", message: "詳細" });
    expect(proto.code).toBe("unknown");
    expect(proto.title).toBe("エラーが発生しました");
    expect(proto.text).toBe("エラーが発生しました: 詳細");

    const future = formatError({ code: "future_error_code", message: "新規エラー" });
    expect(future.code).toBe("unknown");
    expect(future.title).toBe("エラーが発生しました");
    expect(future.text).toBe("エラーが発生しました: 新規エラー");
  });
});
