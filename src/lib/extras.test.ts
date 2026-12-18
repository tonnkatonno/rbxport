import { describe, expect, it, vi } from "vitest";

import { TREE_ROOT, type Backend, type SmartRule, type TreeNode } from "@/ipc/types";
import { EXTRAS_FOLDER, NEWEST_LIST, NOT_SHORT, ensureExtras, findExtras, findInExtras, isOldNewestRule, keepNewestList, newestRule } from "./extras";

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

/** What Create Newest Tracks Playlist made before it left out the short tracks. */
const OLD_RULE: SmartRule = { logic: "all", conditions: [{ property: "myTag", operator: "9", left: "7", right: "", unit: "" }] };

describe("newestRule", () => {
  it("leaves out the tag when there is one, and the tracks of ten seconds or less", () => {
    expect(newestRule("7")).toEqual({
      logic: "all",
      conditions: [
        { property: "myTag", operator: "9", left: "7", right: "", unit: "" },
        { property: "duration", operator: "3", left: "10", right: "", unit: "" },
      ],
    });
  });

  it("admits every track with a day added when there is no tag, not none", () => {
    // A rule with no conditions admits nothing; "after 1970" admits what was ever added.
    expect(newestRule(undefined)).toEqual({
      logic: "all",
      conditions: [
        { property: "stockDate", operator: "3", left: "1970-01-01", right: "", unit: "" },
        NOT_SHORT,
      ],
    });
  });
});

describe("isOldNewestRule", () => {
  it("knows the rule of the first Create Newest Tracks Playlist, and nothing that was changed", () => {
    expect(isOldNewestRule(OLD_RULE)).toBe(true);
    expect(isOldNewestRule(newestRule("7"))).toBe(false);
    expect(isOldNewestRule({ ...OLD_RULE, logic: "any" })).toBe(false);
    expect(isOldNewestRule({ logic: "all", conditions: [] })).toBe(false);
    expect(isOldNewestRule({ logic: "all", conditions: [{ ...OLD_RULE.conditions[0]!, operator: "8" }] })).toBe(false);
    expect(isOldNewestRule({ logic: "all", conditions: [{ property: "artist", operator: "9", left: "x", right: "", unit: "" }] })).toBe(false);
  });
});

describe("keepNewestList", () => {
  /**
   * A backend over a tree that takes the edits `keepNewestList` makes: a folder
   * goes last of the top level, a smart playlist last of its folder, a move
   * to index 0 puts a node first of its new folder.
   */
  function fake(start: TreeNode[], tags: { id: string; name: string }[] | "fails" = [], rules: Record<string, SmartRule> = {}) {
    let tree = start;
    let next = 100;
    const depthOf = (parent: string) => (parent === TREE_ROOT ? 1 : (tree.find((n) => n.id === parent)?.depth ?? 0) + 1);
    /** Puts `node` first or last among `parent`'s children, with what is under it (a folder's contents) following. */
    const place = (node: TreeNode, parent: string, first: boolean) => {
      const at = tree.findIndex((n) => n.id === node.id);
      const carried = at < 0 ? [node] : [tree[at]!, ...tree.slice(at + 1).filter((_, k, all) => all.slice(0, k + 1).every((m) => m.depth > node.depth))];
      const rest = tree.filter((n) => !carried.includes(n));
      const depth = depthOf(parent);
      const shifted = carried.map((n) => ({ ...n, depth: n.depth - node.depth + depth }));
      let index: number;
      if (parent === TREE_ROOT) {
        const heading = rest.findIndex((n) => n.kind === "collection");
        index = first ? heading + 1 : rest.length;
      } else {
        const p = rest.findIndex((n) => n.id === parent);
        let end = p + 1;
        while (end < rest.length && rest[end]!.depth > rest[p]!.depth) end += 1;
        index = first ? p + 1 : end;
      }
      tree = [...rest.slice(0, index), ...shifted, ...rest.slice(index)];
    };
    const createFolder = vi.fn((name: string, parent: string) => {
      const made = node(`f${next++}`, name, "folder", 1);
      place(made, parent, false);
      return Promise.resolve(1);
    });
    const createSmartPlaylist = vi.fn((name: string, parent: string) => {
      place(node(`s${next++}`, name, "smartPlaylist", 1), parent, false);
      return Promise.resolve(1);
    });
    const movePlaylist = vi.fn((id: string, parent: string, index?: number) => {
      place(tree.find((n) => n.id === id)!, parent, index === 0);
      return Promise.resolve({} as never);
    });
    const setSmartRule = vi.fn((playlist: string, rule: SmartRule) => {
      rules[playlist] = rule;
      return Promise.resolve(1);
    });
    const backend = {
      playlistTree: () => Promise.resolve(tree),
      trackLookups: () => (tags === "fails"
        ? Promise.reject(new Error("no tags"))
        : Promise.resolve({ myTagCategories: [{ id: "c1", name: "Genre", tags: tags.map((t) => ({ ...t, order: 0 })) }] } as never)),
      smartRule: (id: string) => (rules[id] === undefined ? Promise.reject(new Error("no such rule")) : Promise.resolve(rules[id])),
      edits: { createFolder, createSmartPlaylist, movePlaylist, setSmartRule },
    } as unknown as Pick<Backend, "playlistTree" | "trackLookups" | "smartRule" | "edits">;
    return { backend, createFolder, createSmartPlaylist, movePlaylist, setSmartRule, rules, names: () => tree.slice(2).map((n) => `${"  ".repeat(n.depth - 1)}${n.name}`) };
  }

  it("does nothing when extras already has a list called Newest, of any kind, with a rule of its own", async () => {
    for (const kind of ["smartPlaylist", "playlist"] as const) {
      const f = fake([...HEAD, node("2", "extras", "folder", 1), node("3", "newest", kind, 2)], [], { "3": newestRule("7") });
      expect(await keepNewestList(f.backend, [])).toEqual({ kind: "present" });
      expect(f.createFolder).not.toHaveBeenCalled();
      expect(f.createSmartPlaylist).not.toHaveBeenCalled();
      expect(f.movePlaylist).not.toHaveBeenCalled();
      expect(f.setSmartRule).not.toHaveBeenCalled();
    }
  });

  it("leaves out the short tracks of a Newest in extras that still has the first rule", async () => {
    const f = fake([...HEAD, node("2", "extras", "folder", 1), node("3", "Newest", "smartPlaylist", 2)], [], { "3": OLD_RULE });
    const outcome = await keepNewestList(f.backend, ["3"]);
    expect(outcome).toEqual({ kind: "updated", id: "3", said: "Newest now leaves out tracks of 10 seconds or less." });
    expect(f.setSmartRule).toHaveBeenCalledWith("3", { logic: "all", conditions: [...OLD_RULE.conditions, NOT_SHORT] });
    // The next start finds it done.
    expect(await keepNewestList(f.backend, ["3"])).toEqual({ kind: "present" });
    expect(f.setSmartRule).toHaveBeenCalledTimes(1);
  });

  it("does not touch a Newest whose rule was changed, or whose rule cannot be read", async () => {
    for (const rules of [
      { "3": { logic: "any", conditions: OLD_RULE.conditions } as SmartRule },
      { "3": { logic: "all", conditions: [{ ...OLD_RULE.conditions[0]!, operator: "8" }] } as SmartRule },
      {},
    ]) {
      const f = fake([...HEAD, node("2", "extras", "folder", 1), node("3", "Newest", "smartPlaylist", 2)], [], rules);
      expect(await keepNewestList(f.backend, ["3"])).toEqual({ kind: "present" });
      expect(f.setSmartRule).not.toHaveBeenCalled();
    }
  });

  it("makes extras first of the top level and the list in it, leaving out the minimal tag", async () => {
    const f = fake([...HEAD, node("1", "Mix", "playlist", 1)], [{ id: "7", name: "Minimal" }]);
    const outcome = await keepNewestList(f.backend, []);
    expect(outcome).toMatchObject({ kind: "made", said: "Created Newest in the extras folder." });
    expect(f.createSmartPlaylist).toHaveBeenCalledWith(NEWEST_LIST, "f100", newestRule("7"));
    expect(f.names()).toEqual(["extras", "  Newest", "Mix"]);
    expect("id" in outcome && outcome.id).toBe("s101");
  });

  it("makes the list without the tag when the library has none, and says so", async () => {
    const f = fake([...HEAD], [{ id: "9", name: "Warm" }]);
    const outcome = await keepNewestList(f.backend, []);
    expect(f.createSmartPlaylist).toHaveBeenCalledWith(NEWEST_LIST, expect.any(String), newestRule(undefined));
    expect(outcome.kind === "made" && outcome.said).toContain("No My Tag called minimal yet");
  });

  it("makes the list too when the tags cannot be read", async () => {
    const f = fake([...HEAD], "fails");
    expect((await keepNewestList(f.backend, [])).kind).toBe("made");
    expect(f.createSmartPlaylist).toHaveBeenCalledWith(NEWEST_LIST, expect.any(String), newestRule(undefined));
  });

  it("puts the new list first in an extras that holds other things already", async () => {
    const f = fake([...HEAD, node("2", "extras", "folder", 1), node("3", "Double Possibilities", "folder", 2), node("4", "Rated GOOD", "playlist", 3)], [{ id: "7", name: "minimal" }]);
    const outcome = await keepNewestList(f.backend, []);
    expect(outcome.kind).toBe("made");
    expect(f.createFolder).not.toHaveBeenCalled();
    expect(f.movePlaylist).toHaveBeenCalledTimes(1);
    expect(f.names()).toEqual(["extras", "  Newest", "  Double Possibilities", "    Rated GOOD"]);
  });

  it("moves in the Newest list that was made earlier and listed newest first, not making a second", async () => {
    const f = fake([...HEAD, node("1", "Mix", "playlist", 1), node("5", "Newest", "smartPlaylist", 1)], [], { "5": newestRule("7") });
    const outcome = await keepNewestList(f.backend, ["5"]);
    expect(outcome).toEqual({ kind: "moved", id: "5", said: "Moved Newest into the extras folder." });
    expect(f.createSmartPlaylist).not.toHaveBeenCalled();
    expect(f.names()).toEqual(["extras", "  Newest", "Mix"]);
  });

  it("leaves out the short tracks of the earlier list as it moves it in", async () => {
    const f = fake([...HEAD, node("5", "Newest", "smartPlaylist", 1)], [], { "5": OLD_RULE });
    const outcome = await keepNewestList(f.backend, ["5"]);
    expect(outcome).toEqual({
      kind: "moved",
      id: "5",
      said: "Moved Newest into the extras folder. Newest now leaves out tracks of 10 seconds or less.",
    });
    expect(f.setSmartRule).toHaveBeenCalledWith("5", { logic: "all", conditions: [...OLD_RULE.conditions, NOT_SHORT] });
  });

  it("does not take for its own a Newest that was not made that way, or a plain playlist of that name", async () => {
    const f = fake([...HEAD, node("5", "Newest", "smartPlaylist", 1), node("6", "newest", "playlist", 1)]);
    const outcome = await keepNewestList(f.backend, []);
    expect(outcome.kind).toBe("made");
    expect(f.names()).toEqual(["extras", "  Newest", "Newest", "newest"]);
  });
});
