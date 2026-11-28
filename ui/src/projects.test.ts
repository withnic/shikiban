import { describe, expect, it } from "vitest";
import type { ProjectListItem } from "./api";
import { buildProjectRows, findSelectedProject, normalizePathKey } from "./projects";

describe("projects view model", () => {
  const sampleProjects: ProjectListItem[] = [
    {
      path: "C:\\Users\\me\\projects\\Alpha",
      name: "Alpha",
      registered: true,
      missing: false,
      last_opened_at: "2026-11-28T08:00:00Z",
    },
    {
      path: "C:\\Users\\me\\projects\\Gone",
      name: "Gone",
      registered: true,
      missing: true,
      last_opened_at: "2026-11-28T07:00:00Z",
    },
    {
      path: "C:\\Users\\me\\projects\\Discovered",
      name: "Discovered",
      registered: false,
      missing: false,
      last_opened_at: null,
    },
  ];

  it("builds row view models with selection, missing, workspace, and remove flags", () => {
    const rows = buildProjectRows(sampleProjects, "c:\\users\\me\\projects\\alpha\\");
    expect(rows).toHaveLength(3);

    expect(rows[0]).toEqual({
      path: "C:\\Users\\me\\projects\\Alpha",
      name: "Alpha",
      registered: true,
      missing: false,
      isSelected: true,
      badgeText: null,
      badgeKind: null,
      canRemove: true,
    });

    expect(rows[1]).toEqual({
      path: "C:\\Users\\me\\projects\\Gone",
      name: "Gone",
      registered: true,
      missing: true,
      isSelected: false,
      badgeText: "見つからない",
      badgeKind: "missing",
      canRemove: true,
    });

    expect(rows[2]).toEqual({
      path: "C:\\Users\\me\\projects\\Discovered",
      name: "Discovered",
      registered: false,
      missing: false,
      isSelected: false,
      badgeText: "ワークスペース",
      badgeKind: "workspace",
      canRemove: false,
    });
  });

  it("finds selected project case-insensitively", () => {
    const found = findSelectedProject(sampleProjects, "c:/users/me/projects/gone");
    expect(found?.name).toBe("Gone");
    expect(findSelectedProject(sampleProjects, null)).toBeNull();
    expect(findSelectedProject(sampleProjects, "C:\\does\\not\\exist")).toBeNull();
  });

  it("normalizes path keys consistently", () => {
    expect(normalizePathKey("C:/Foo/Bar/")).toBe("c:\\foo\\bar");
    expect(normalizePathKey("C:\\")).toBe("c:\\");
  });
});
