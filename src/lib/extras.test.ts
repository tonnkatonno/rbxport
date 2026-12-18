import { describe, expect, it, vi } from "vitest";

import { TREE_ROOT, type Backend, type TreeNode } from "@/ipc/types";
import { EXTRAS_FOLDER, ensureExtras, findExtras, findInExtras } from "./extras";

const node = (id: string, name: string, kind: TreeNode["kind"], depth: number): TreeNode => ({ id, name, kind, depth });

/** The headings, then the top level at depth 1 and what is inside folders deeper. */
const HEAD = [node("all", "All Tracks", "allTracks", 0), node("playlists", "Playlists", "collection", 0)];

describe("findExtras", () => {
  it("finds the top-level folder called extras, whatever its case", () => {
    const tree = [...HEAD, node("1", "Mix", "playlist", 1), node("2", " Extras ", "folder", 1), node("3", "Newest", "smartPlaylist", 2)];
    expect(findExtras(tree)?.id).toBe("2");
  });

  it("does not take a playlist of that name, a folder deeper down, or the lack of one", () => {
    expect(findExtras([...HEAD, node("1", "extras", "playlist", 1)])).toBeNull();
    expect(findExtras([...HEAD, node("1", "Gigs", "folder", 1), node("2", "extras", "folder", 2)])).toBeNull();
    expect(findExtras(HEAD)).toBeNull();
  });
});

describe("findInExtras", () => {
  const tree = [
    ...HEAD,
    node("1", "Newest", "playlist", 1),
    node("2", "extras", "folder", 1),
    node("3", "Newest", "smartPlaylist", 2),
    node("4", "Double Possibilities", "folder", 2),
    node("5", "Rated GOOD", "playlist", 3),
  ];

  it("finds what sits directly in extras by name, whatever its case", () => {
    expect(findInExtras(tree, "newest")?.id).toBe("3");
    expect(findInExtras(tree, "Double Possibilities")?.id).toBe("4");
  });

  it("does not look below it, or outside it", () => {
    expect(findInExtras(tree, "Rated GOOD")).toBeNull();
    expect(findInExtras([...HEAD, node("1", "Newest", "playlist", 1)], "Newest")).toBeNull();
  });
});

describe("ensureExtras", () => {
  /** A backend that holds a tree and takes the two edits `ensureExtras` makes. */
  function fake(start: TreeNode[]) {
    let tree = start;
    const createFolder = vi.fn((name: string, parent: string) => {
      // New folders go last of the top level, as the library makes them.
      tree = [...tree, node("90", name, "folder", 1)];
      return Promise.resolve(parent === TREE_ROOT ? 1 : 0);
    });
    const movePlaylist = vi.fn((id: string, _parent: string, index?: number) => {
      const moved = tree.find((n) => n.id === id);
      if (moved !== undefined && index === 0) tree = [...tree.slice(0, 2), moved, ...tree.slice(2).filter((n) => n.id !== id)];
      return Promise.resolve({} as never);
    });
    const backend = {
      playlistTree: () => Promise.resolve(tree),
      edits: { createFolder, movePlaylist },
    } as unknown as Pick<Backend, "playlistTree" | "edits">;
    return { backend, createFolder, movePlaylist, tree: () => tree };
  }

  it("answers the folder that is there, and edits nothing", async () => {
    const f = fake([...HEAD, node("2", "Extras", "folder", 1)]);
    expect(await ensureExtras(f.backend)).toBe("2");
    expect(f.createFolder).not.toHaveBeenCalled();
    expect(f.movePlaylist).not.toHaveBeenCalled();
  });

  it("makes the folder first of the top level when there is none", async () => {
    const f = fake([...HEAD, node("1", "Mix", "playlist", 1)]);
    expect(await ensureExtras(f.backend)).toBe("90");
    expect(f.createFolder).toHaveBeenCalledWith(EXTRAS_FOLDER, TREE_ROOT);
    expect(f.movePlaylist).toHaveBeenCalledWith("90", TREE_ROOT, 0);
    expect(f.tree().map((n) => n.name).slice(2)).toEqual([EXTRAS_FOLDER, "Mix"]);
  });
});
