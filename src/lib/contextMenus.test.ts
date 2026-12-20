import { describe, expect, it } from "vitest";

import {
  deckMenu, deleteKeyAction, deviceTrackMenu, deviceTreeMenu, doubleRows, enabled, entriesOf, MISSING_TRACK_MENU, MISSING_TRACK_TITLE,
  ORDER_WORDS, partnerLabel, SEPARATOR, shortcutMenu, TRACK_MENU, trackMenuFor, treeMenu, type DoubleMenuPartner, type MenuContext, type MenuRow,
} from "./contextMenus";

const OPEN: MenuContext = { inPlaylist: true, hasFile: true, readOnly: false };

describe("MISSING_TRACK_MENU", () => {
  it("is rekordbox's menu over a missing track, under its heading", () => {
    // [OBS rekordbox 7.2.14, Winrig chris-win11 2026-10-08, issue #201]
    expect(MISSING_TRACK_TITLE).toBe("File is Missing");
    expect(MISSING_TRACK_MENU.map((row) => (row === SEPARATOR ? row : row.label))).toEqual([
      "Auto Relocate",
      "Relocate",
      "Remove from Collection",
    ]);
  });

  it("writes, so a read-only library greys all three", () => {
    for (const entry of entriesOf(MISSING_TRACK_MENU)) {
      expect(enabled(entry, OPEN), entry.label).toBe(true);
      expect(enabled(entry, { ...OPEN, readOnly: true }), entry.label).toBe(false);
    }
  });
});

describe("TRACK_MENU", () => {
  it("is rekordbox's own list, in its own order, less the cloud", () => {
    // Transcribed from a capture of the menu open. If this drifts, the app has
    // stopped matching the thing it is a clone of — with the deliberate
    // exception of Cloud Library Sync, which is left out rather than greyed.
    expect(entriesOf(TRACK_MENU).map((e) => e.label)).toEqual([
      "Load",
      "Import To Collection",
      "Analyze Track",
      // Ours, not rekordbox's.
      "Generate Stems",
      "Remove Stems",
      "Calculate 10 Best Double Possibilities",
      "Calculate 10 Best Transition Possibilities",
      "Analysis Lock",
      "Add To Playlist",
      "Add To Tag List",
      "Reload Tag",
      "Get Info from iTunes",
      "Track Type",
      "Export Track",
      "Auto Load Hot Cue",
      "Reset DJ Play Count",
      "Add New Analysis Data",
      "Convert Memory Cues to Hot Cues",
      "Remove from Playlist",
      "Remove from Collection",
      "Remove from History",
      "Show information",
      "Show in Finder",
      "Track information",
    ]);
  });

  it("keeps the capture's seven separators", () => {
    expect(TRACK_MENU.filter((row) => row === SEPARATOR)).toHaveLength(7);
  });

  it("marks the entries that open a submenu", () => {
    const arrows = entriesOf(TRACK_MENU).filter((e) => e.submenu).map((e) => e.label);
    expect(arrows).toEqual([
      "Load",
      "Calculate 10 Best Double Possibilities",
      "Calculate 10 Best Transition Possibilities",
      "Analysis Lock",
      "Add To Playlist",
      "Track Type",
      "Export Track",
      "Auto Load Hot Cue",
      "Track information",
    ]);
  });
});

describe("trackMenuFor", () => {
  const load = (players: number) =>
    entriesOf(trackMenuFor(players)).find((e) => e.label === "Load");

  it("offers the players the layout is drawing and no others", () => {
    expect(load(0)?.items).toBeUndefined();
    expect(entriesOf(load(1)?.items ?? []).map((e) => e.label)).toEqual([
      "Load track to player 1",
    ]);
    expect(entriesOf(load(2)?.items ?? []).map((e) => e.label)).toEqual([
      "Load track to player 1",
      "Load track to player 2",
    ]);
  });

  it("leaves the rest of rekordbox's list exactly as it was", () => {
    expect(entriesOf(trackMenuFor(2)).map((e) => e.label)).toEqual(
      entriesOf(TRACK_MENU).map((e) => e.label),
    );
    expect(trackMenuFor(2).filter((row) => row === SEPARATOR)).toHaveLength(7);
  });

  it("keeps Load greyed with no player to load into, and live with one", () => {
    // The arrow is drawn either way, which is what rekordbox does with an
    // entry a given selection cannot use.
    expect(load(0)?.submenu).toBe(true);
    expect(enabled(load(0) ?? { label: "Load", action: null }, OPEN)).toBe(false);
    expect(enabled(load(2) ?? { label: "Load", action: null }, OPEN)).toBe(true);
  });
});

describe("Calculate 10 Best Double Possibilities", () => {
  const partner = (id: string, fit: number | null, facts = "5A \u00b7 174"): DoubleMenuPartner => ({
    id, title: `Title ${id}`, artist: `Artist ${id}`, fit, facts, tip: `tip ${id}`,
  });
  const entry = (rows: readonly MenuRow<string>[]) => entriesOf(rows).find((e) => e.label === "Calculate 10 Best Double Possibilities");
  const labels = (rows: readonly MenuRow<string>[]) => rows.map((row) => (row === SEPARATOR ? row : row.label));

  it("is live by its own action, whatever is under its arrow yet", () => {
    // Before the click there is nothing under it but a greyed hint, and the click is what fills it.
    const row = entry(trackMenuFor(2));
    expect(row?.action).toBe("doublePartners");
    expect(row?.submenu).toBe(true);
    expect(enabled(row ?? { label: "", action: null }, OPEN)).toBe(true);
    expect(entriesOf(row?.items ?? []).every((child) => child.action === null)).toBe(true);
  });

  it("asks nothing of the library, so a library rekordbox holds does not grey it", () => {
    const row = entry(trackMenuFor(2)) ?? { label: "", action: null };
    expect(enabled(row, { ...OPEN, readOnly: true })).toBe(true);
    // A file the library does not hold has no id for the searcher to know.
    expect(enabled(row, { ...OPEN, loose: true })).toBe(false);
  });

  it("shows a spinner while the searcher works, and says why when it could not", () => {
    expect(doubleRows({ status: "loading" })).toEqual([{ label: "Calculating\u2026", action: null, busy: true }]);
    const failed = doubleRows({ status: "failed", message: "Double Possibilities is not running" });
    expect(labels(failed)).toEqual(["Double Possibilities is not running", SEPARATOR, "Try again"]);
    expect(entriesOf(failed).at(-1)).toMatchObject({ action: "doublePartners", keepOpen: true });
  });

  it("lists the partners best first with the ear's percentage, and keeps the menu open for the next step", () => {
    const rows = doubleRows({ status: "list", partners: [partner("7", 87.4), partner("9", null)] });
    expect(entriesOf(rows).map((e) => [e.label, e.action, e.detail, e.keepOpen, e.tip])).toEqual([
      ["Artist 7 \u2013 Title 7", "doublePick:7", "87%", true, "tip 7"],
      ["Artist 9 \u2013 Title 9", "doublePick:9", "\u2013", true, "tip 9"],
    ]);
  });

  it("shows key and tempo where none of the ten has a percentage, and a dash only where one lacks it", () => {
    // Most tracks have not been measured, and ten dashes would say nothing.
    const none = doubleRows({ status: "list", partners: [partner("7", null), partner("9", null, "")] });
    expect(entriesOf(none).map((e) => e.detail)).toEqual(["5A \u00b7 174", "\u2013"]);
    // With one percentage in the list, the others are plainly without.
    const some = doubleRows({ status: "list", partners: [partner("7", 80), partner("9", null)] });
    expect(entriesOf(some).map((e) => e.detail)).toEqual(["80%", "\u2013"]);
  });

  it("heads a list that has columns, and gives each row the pair score before the ear's percentage", () => {
    const partners = [
      { ...partner("7", 87.4), pairScore: 63.2 },
      { ...partner("9", null), pairScore: null },
    ];
    const rows = doubleRows({ status: "list", partners, columns: { picked: "Best by ear %", score: true, sortedBy: "ear" } });
    expect(entriesOf(rows).map((e) => [e.label, e.action, e.figures, e.detail])).toEqual([
      ["Best by ear %", null, ["Score"], "Ear \u25be"],
      ["Artist 7 \u2013 Title 7", "doublePick:7", ["63%"], "87%"],
      ["Artist 9 \u2013 Title 9", "doublePick:9", ["\u2013"], "\u2013"],
    ]);
    // The mark follows the order: the score's column carries it when the list is ordered by it, and none when it is as picked.
    const byScore = doubleRows({ status: "list", partners, columns: { picked: "Best by score", score: true, sortedBy: "score" } });
    expect(entriesOf(byScore)[0]).toMatchObject({ figures: ["Score \u25be"], detail: "Ear" });
    const asPicked = doubleRows({ status: "list", partners, columns: { picked: "Random pick", score: true, sortedBy: null } });
    expect(entriesOf(asPicked)[0]).toMatchObject({ label: "Random pick", figures: ["Score"], detail: "Ear" });
  });

  it("has no score column when the pair score has none, but still heads the ear's percentage", () => {
    const rows = doubleRows({
      status: "list", partners: [partner("7", 80), partner("9", null)], columns: { picked: "Best by ear %", score: false, sortedBy: "ear" },
    });
    expect(entriesOf(rows).map((e) => [e.figures, e.detail])).toEqual([[undefined, "Ear \u25be"], [undefined, "80%"], [undefined, "\u2013"]]);
  });

  it("keeps the key and tempo for a list with no percentage and no score, and says so in the header", () => {
    const rows = doubleRows({
      status: "list", partners: [partner("7", null), partner("9", null)], columns: { picked: "Best by ear %", score: false, sortedBy: "ear" },
    });
    expect(entriesOf(rows).map((e) => e.detail)).toEqual(["Key \u00b7 BPM", "5A \u00b7 174", "5A \u00b7 174"]);
    // With a score column the rows must stay as wide as one another, so a missing percentage is a dash.
    const scored = doubleRows({
      status: "list", partners: [{ ...partner("7", null), pairScore: 12 }], columns: { picked: "Best by ear %", score: true, sortedBy: null },
    });
    expect(entriesOf(scored).map((e) => e.detail)).toEqual(["Ear", "\u2013"]);
  });

  it("puts no header over a list with nothing in it", () => {
    expect(doubleRows({ status: "list", partners: [], columns: { picked: "Best by ear %", score: true, sortedBy: "ear" } })).toEqual([
      { label: "No partner found", action: null },
    ]);
  });

  it("says so when nothing fits, and what else the answer says under the list", () => {
    expect(doubleRows({ status: "list", partners: [] })).toEqual([{ label: "No partner found", action: null }]);
    // Nothing found says so first, and the reason follows it.
    expect(labels(doubleRows({ status: "list", partners: [], note: "the seed has no key or BPM" }))).toEqual([
      "No partner found", SEPARATOR, "the seed has no key or BPM",
    ]);
    const rows = doubleRows({ status: "list", partners: [partner("7", 80)], note: "2 more not in this library" });
    expect(labels(rows)).toEqual(["Artist 7 \u2013 Title 7", SEPARATOR, "2 more not in this library"]);
    // A note can be longer than the row is wide: the hover text holds all of it.
    expect(entriesOf(rows).at(-1)?.tip).toBe("2 more not in this library");
  });

  it("says the list kept to the searcher's narrowing, above anything else the answer says", () => {
    const rows = doubleRows({
      status: "list",
      partners: [partner("7", 80)],
      narrowing: "Narrowed to 6 playlists / folders (3,455 tracks)",
      note: "2 more not in this library",
    });
    expect(labels(rows)).toEqual([
      "Artist 7 \u2013 Title 7", SEPARATOR, "Narrowed to 6 playlists / folders (3,455 tracks)", "2 more not in this library",
    ]);
    expect(entriesOf(rows).slice(1).every((e) => e.action === null && e.tip === e.label)).toBe(true);
    // A narrowing that left nothing to offer: it still says it, after the plain "nothing found".
    expect(labels(doubleRows({ status: "list", partners: [], narrowing: "Narrowed to 2 playlists / folders (40 tracks)" }, "transition"))).toEqual([
      "No transition found", SEPARATOR, "Narrowed to 2 playlists / folders (40 tracks)",
    ]);
  });

  it("asks which player once one is picked, and offers the way back", () => {
    const rows = doubleRows({
      status: "where",
      partner: partner("7", 87),
      targets: [
        { token: "deck1", label: "Player 1 (this window)" },
        { token: "link3", label: "CDJ 3 (LINK)", tip: "CDJ-2000NXS2" },
      ],
    });
    expect(labels(rows)).toEqual([
      "Load \u201cArtist 7 \u2013 Title 7\u201d to:", SEPARATOR, "Player 1 (this window)", "CDJ 3 (LINK)", SEPARATOR, "Back to the list",
    ]);
    const live = entriesOf(rows).filter((e) => e.action !== null);
    expect(live.map((e) => [e.action, e.keepOpen])).toEqual([
      ["doubleLoad:deck1", undefined], ["doubleLoad:link3", undefined], ["doubleBack", true],
    ]);
  });

  it("says so when there is no player to load into", () => {
    const rows = doubleRows({ status: "where", partner: partner("7", 87), targets: [] });
    expect(entriesOf(rows).some((e) => e.label.startsWith("No player to load into") && e.action === null)).toBe(true);
  });

  it("names how many it asks for, ten unless Preferences say otherwise, in both entries", () => {
    expect(partnerLabel("double")).toBe("Calculate 10 Best Double Possibilities");
    expect(partnerLabel("transition")).toBe("Calculate 10 Best Transition Possibilities");
    expect(partnerLabel("double", 25)).toBe("Calculate 25 Best Double Possibilities");
    const rows = trackMenuFor(2, [], [], { partnerCount: 25 });
    const bound = entriesOf(rows).filter((e) => e.action === "doublePartners" || e.action === "transitionPartners");
    expect(bound.map((e) => [e.action, e.label])).toEqual([
      ["doublePartners", "Calculate 25 Best Double Possibilities"],
      ["transitionPartners", "Calculate 25 Best Transition Possibilities"],
    ]);
    // Everything else about the entries is as it was: the arrow, the rule, what is under it.
    expect(bound.every((e) => e.submenu === true && e.needs === "track")).toBe(true);
    expect(entry(trackMenuFor(2))?.label).toBe("Calculate 10 Best Double Possibilities");
    expect(entriesOf(trackMenuFor(2, [], [], { partnerCount: 1 })).some((e) => e.label === "Calculate 1 Best Double Possibilities")).toBe(true);
  });

  it("is filled in by trackMenuFor for the state it is given, and by the hint before that", () => {
    const loading = entry(trackMenuFor(2, [], [], { double: { status: "loading" } }));
    expect(loading?.items).toEqual(doubleRows({ status: "loading" }));
    expect(entry(trackMenuFor(2))?.items).toEqual(doubleRows({ status: "idle" }));
  });

  describe("with two lists of doubles", () => {
    const calculate = (rows: readonly MenuRow<string>[]) =>
      entriesOf(rows).filter((e) => e.label.startsWith("Calculate")).map((e) => [e.action, e.label]);

    it("has a second Calculate entry, and each says what its list is picked by", () => {
      const two = (partnerPick: "ear" | "score" | "random") =>
        calculate(trackMenuFor(2, [], [], { double2: { status: "idle" }, partnerPick, partnerCount: 25 }));
      expect(two("ear")).toEqual([
        ["doublePartners", "Calculate 25 Best Double Possibilities (by ear %)"],
        ["doublePartners2", "Calculate 25 Best Double Possibilities (by score)"],
        ["transitionPartners", "Calculate 25 Best Transition Possibilities"],
      ]);
      // The second is picked by the other figure, and by the ear's after a random list.
      expect(two("score").slice(0, 2)).toEqual([
        ["doublePartners", "Calculate 25 Best Double Possibilities (by score)"],
        ["doublePartners2", "Calculate 25 Best Double Possibilities (by ear %)"],
      ]);
      expect(two("random").slice(0, 2).map(([, label]) => label)).toEqual([
        "Calculate 25 Best Double Possibilities (random)",
        "Calculate 25 Best Double Possibilities (by ear %)",
      ]);
    });

    it("keeps the one entry, with its plain name, when there is no second list", () => {
      expect(calculate(trackMenuFor(2, [], [], { partnerPick: "score", partnerCount: 25 }))).toEqual([
        ["doublePartners", "Calculate 25 Best Double Possibilities"],
        ["transitionPartners", "Calculate 25 Best Transition Possibilities"],
      ]);
      expect(partnerLabel("double2", 25, "by score")).toBe("Calculate 25 Best Double Possibilities (by score)");
    });

    it("has the second entry beside the first, live by its own action, with its own state under the arrow", () => {
      const rows = entriesOf(trackMenuFor(2, [], [], { double2: { status: "loading" } }));
      const labels = rows.map((e) => e.label);
      expect(labels.findIndex((l) => l.includes("Double Possibilities (by score)"))).toBe(
        labels.findIndex((l) => l.includes("Double Possibilities (by ear %)")) + 1,
      );
      const second = rows.find((e) => e.action === "doublePartners2");
      expect(second?.submenu).toBe(true);
      expect(second?.needs).toBe("track");
      expect(second?.items).toEqual(doubleRows({ status: "loading" }, "double2"));
      // The first is still the idle hint: the two entries do not share what is under them.
      expect(rows.find((e) => e.action === "doublePartners")?.items).toEqual(doubleRows({ status: "idle" }));
    });

    it("has steps of its own, so a pick in one list is not a pick in the other", () => {
      const list = doubleRows({ status: "list", partners: [partner("7", 87)] }, "double2");
      expect(entriesOf(list).find((e) => e.action === "doublePick2:7")).toBeDefined();
      expect(entriesOf(list).some((e) => e.action === "doublePick:7")).toBe(false);
      const where = entriesOf(doubleRows({ status: "where", partner: partner("7", 87), targets: [{ token: "deck1", label: "Player 1 (this window)" }] }, "double2"));
      expect(where.map((e) => e.action)).toEqual([null, "doubleLoad2:deck1", "doubleBack2"]);
      const failed = entriesOf(doubleRows({ status: "failed", message: "not running" }, "double2"));
      expect(failed.at(-1)?.action).toBe("doublePartners2");
      expect(entriesOf(doubleRows({ status: "list", partners: [] }, "double2")).at(0)?.label).toBe("No partner found");
    });
  });
});

describe("Calculate 10 Best Transition Possibilities", () => {
  const partner = (id: string, facts = "5A \u00b7 174"): DoubleMenuPartner => ({
    id, title: `Title ${id}`, artist: `Artist ${id}`, fit: null, facts, tip: `tip ${id}`,
  });
  const entry = (rows: readonly MenuRow<string>[]) =>
    entriesOf(rows).find((e) => e.label === "Calculate 10 Best Transition Possibilities");
  const doubleEntry = (rows: readonly MenuRow<string>[]) =>
    entriesOf(rows).find((e) => e.label === "Calculate 10 Best Double Possibilities");
  const labels = (rows: readonly MenuRow<string>[]) => rows.map((row) => (row === SEPARATOR ? row : row.label));

  it("sits under the double entry, live by its own action, whatever is under its arrow yet", () => {
    const rows = entriesOf(trackMenuFor(2)).map((e) => e.label);
    expect(rows.indexOf("Calculate 10 Best Transition Possibilities")).toBe(rows.indexOf("Calculate 10 Best Double Possibilities") + 1);
    const row = entry(trackMenuFor(2));
    expect(row?.action).toBe("transitionPartners");
    expect(row?.submenu).toBe(true);
    expect(enabled(row ?? { label: "", action: null }, OPEN)).toBe(true);
    expect(entriesOf(row?.items ?? []).every((child) => child.action === null)).toBe(true);
    // A file the library does not hold has no id for the searcher to know, here as for the doubles.
    expect(enabled(row ?? { label: "", action: null }, { ...OPEN, loose: true })).toBe(false);
    expect(enabled(row ?? { label: "", action: null }, { ...OPEN, readOnly: true })).toBe(true);
  });

  it("carries actions of its own, so a click never lands on the doubles' list", () => {
    const rows = doubleRows({
      status: "where",
      partner: partner("7"),
      targets: [{ token: "deck1", label: "Player 1 (this window)" }, { token: "link3", label: "CDJ 3 (LINK)" }],
    }, "transition");
    expect(entriesOf(rows).filter((e) => e.action !== null).map((e) => e.action)).toEqual([
      "transitionLoad:deck1", "transitionLoad:link3", "transitionBack",
    ]);
    const list = doubleRows({ status: "list", partners: [partner("7"), partner("9")] }, "transition");
    expect(entriesOf(list).map((e) => [e.action, e.keepOpen])).toEqual([["transitionPick:7", true], ["transitionPick:9", true]]);
    const failed = doubleRows({ status: "failed", message: "Double Possibilities is not running" }, "transition");
    expect(entriesOf(failed).at(-1)).toMatchObject({ label: "Try again", action: "transitionPartners", keepOpen: true });
    // The doubles' rows are what they were without the argument.
    expect(doubleRows({ status: "list", partners: [partner("7")] })).toEqual(doubleRows({ status: "list", partners: [partner("7")] }, "double"));
    expect(entriesOf(doubleRows({ status: "list", partners: [partner("7")] })).map((e) => e.action)).toEqual(["doublePick:7"]);
  });

  it("shows key and tempo on every row, since a transition has no percentage, and a dash only where there is neither", () => {
    const rows = doubleRows({ status: "list", partners: [partner("7"), partner("9", "")] }, "transition");
    expect(entriesOf(rows).map((e) => e.detail)).toEqual(["5A \u00b7 174", "\u2013"]);
  });

  it("says so in its own words when nothing fits", () => {
    expect(doubleRows({ status: "list", partners: [] }, "transition")).toEqual([{ label: "No transition found", action: null }]);
    expect(labels(doubleRows({ status: "list", partners: [], note: "the seed has no key or BPM" }, "transition"))).toEqual([
      "No transition found", SEPARATOR, "the seed has no key or BPM",
    ]);
  });

  it("is filled in by trackMenuFor from its own state, apart from the doubles'", () => {
    const rows = trackMenuFor(2, [], [], { transition: { status: "loading" }, double: { status: "list", partners: [partner("7")] } });
    expect(entry(rows)?.items).toEqual(doubleRows({ status: "loading" }, "transition"));
    expect(doubleEntry(rows)?.items).toEqual(doubleRows({ status: "list", partners: [partner("7")] }));
    expect(entry(trackMenuFor(2))?.items).toEqual(doubleRows({ status: "idle" }, "transition"));
  });
});

describe("treeMenu", () => {
  it("offers root creation actions on the Playlists collection, and Sort Items while it holds anything", () => {
    // #443: rekordbox's Playlists heading has Sort Items too, once there is
    // something under it (showTreeViewPopupMenu @0x10011b3cc).
    expect(entriesOf(treeMenu("collection")).map((e) => e.label)).toEqual([
      "Create New Playlist",
      "Create New Intelligent Playlist",
      "Create New Folder",
      "Sort Items",
    ]);
    expect(entriesOf(treeMenu("collection", [], false)).map((e) => e.label)).toEqual([
      "Create New Playlist",
      "Create New Intelligent Playlist",
      "Create New Folder",
    ]);
    expect(treeMenu("collection", [], false).at(-1)).not.toBe(SEPARATOR);
  });

  it("leaves Sort Items out of an empty folder's menu rather than greying it", () => {
    const empty = treeMenu("folder", [], false);
    expect(entriesOf(empty).map((e) => e.label)).not.toContain("Sort Items");
    // Its separator goes with it: Delete Folder and Add To Shortcut keep one
    // separator between them, not two.
    const at = empty.findIndex((row) => row !== SEPARATOR && row.label === "Delete Folder");
    expect(empty.slice(at + 1, at + 3)).toEqual([SEPARATOR, { label: "Add To Shortcut", action: "addToShortcut" }]);
    const full = entriesOf(treeMenu("folder")).find((e) => e.label === "Sort Items");
    expect(full?.action).toBe("sortItems");
    expect(enabled(full ?? { label: "", action: null }, OPEN)).toBe(true);
  });

  it("has Order by on a folder and on the Playlists heading, under Sort Items, only when it is asked for", () => {
    // Not asked for (the default): rekordbox's menu, as it was.
    expect(entriesOf(treeMenu("folder")).map((e) => e.label)).not.toContain("Order by");
    expect(entriesOf(treeMenu("collection")).map((e) => e.label)).not.toContain("Order by");

    const folder = entriesOf(treeMenu("folder", [], true, undefined, false, null)).map((e) => e.label);
    expect(folder.slice(folder.indexOf("Sort Items"), folder.indexOf("Sort Items") + 3)).toEqual(["Sort Items", "Order by", "Add To Shortcut"]);
    const heading = entriesOf(treeMenu("collection", [], true, undefined, false, null)).map((e) => e.label);
    expect(heading).toEqual(["Create New Playlist", "Create New Intelligent Playlist", "Create New Folder", "Sort Items", "Order by"]);
    // A playlist has no children to order.
    for (const kind of ["playlist", "smartPlaylist"] as const) {
      expect(entriesOf(treeMenu(kind, [], true, undefined, false, null)).map((e) => e.label)).not.toContain("Order by");
    }
  });

  it("offers Order by on an empty folder too, because it is the order the next list goes by", () => {
    const empty = treeMenu("folder", [], false, undefined, false, "-created");
    const labelsOf = entriesOf(empty).map((e) => e.label);
    expect(labelsOf).toContain("Order by");
    expect(labelsOf).not.toContain("Sort Items");
    // One separator between Delete Folder and the rows after it, not two.
    const at = empty.findIndex((row) => row !== SEPARATOR && row.label === "Delete Folder");
    expect(empty[at + 1]).toBe(SEPARATOR);
    expect(empty[at + 2]).not.toBe(SEPARATOR);
    expect((empty[at + 2] as { label: string }).label).toBe("Order by");
    const bare = treeMenu("collection", [], false, undefined, false, null);
    expect(entriesOf(bare).map((e) => e.label)).toEqual([
      "Create New Playlist", "Create New Intelligent Playlist", "Create New Folder", "Order by",
    ]);
    expect(bare.at(-1)).not.toBe(SEPARATOR);
  });

  it("lists the four orders and Manual under Order by, with the one in force ticked", () => {
    const orderBy = (order: Parameters<typeof treeMenu>[5]) =>
      entriesOf(treeMenu("folder", [], true, undefined, false, order)).find((e) => e.label === "Order by");
    const none = orderBy(null);
    expect(none?.action).toBeNull();
    expect(none?.submenu).toBe(true);
    expect(entriesOf(none?.items ?? []).map((e) => [e.label, e.action])).toEqual([
      ["Name (A to Z)", "orderBy:name"],
      ["Name (Z to A)", "orderBy:-name"],
      ["Date created (oldest first)", "orderBy:created"],
      ["Date created (newest first)", "orderBy:-created"],
      ["Manual (keep no order)", "orderBy:manual"],
    ]);
    // The menu's wording and the status line's are the same words.
    expect(entriesOf(none?.items ?? []).slice(0, 4).map((e) => e.label.replace(/^./, (first) => first.toLowerCase()))).toEqual(
      (["name", "-name", "created", "-created"] as const).map((order) => ORDER_WORDS[order]),
    );
    const ticks = (order: Parameters<typeof treeMenu>[5]) => entriesOf(orderBy(order)?.items ?? []).map((e) => e.checked === true);
    expect(ticks(null)).toEqual([false, false, false, false, true]);
    expect(ticks("name")).toEqual([true, false, false, false, false]);
    expect(ticks("-name")).toEqual([false, true, false, false, false]);
    expect(ticks("created")).toEqual([false, false, true, false, false]);
    expect(ticks("-created")).toEqual([false, false, false, true, false]);
    // The separator before Manual.
    expect(none?.items?.at(-2)).toBe(SEPARATOR);
  });

  it("makes Order by a write: live over a library that can be written, greyed over one that cannot", () => {
    const sub = entriesOf(treeMenu("folder", [], true, undefined, false, null)).find((e) => e.label === "Order by");
    expect(enabled(sub ?? { label: "", action: null }, OPEN)).toBe(true);
    expect(enabled(sub ?? { label: "", action: null }, { ...OPEN, readOnly: true })).toBe(false);
    for (const choice of entriesOf(sub?.items ?? [])) {
      expect(enabled(choice, OPEN), choice.label).toBe(true);
      expect(enabled(choice, { ...OPEN, readOnly: true }), choice.label).toBe(false);
    }
  });

  it("is rekordbox's own list over a playlist, in its own order, less the cloud", () => {
    // docs/screenshots context-menu-tree@2x: thirteen entries in eight groups.
    // The three cloud rows shared the first group with Export Playlist, and
    // Collaborative playlist had a group of its own; leaving the four out
    // takes it to nine in seven groups; Rename, which the capture has no row
    // for, joins Delete's group and makes ten.
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).toEqual([
      "Export Playlist",
      "Create New Playlist",
      "Create New Intelligent Playlist",
      "Create New Folder",
      "Playlist display setting",
      "Add Artwork",
      "Rename Playlist",
      "Delete Playlist",
      "Export a playlist to a file",
      "Add To Shortcut",
    ]);
    expect(treeMenu("playlist").filter((row) => row === SEPARATOR)).toHaveLength(6);
  });

  it("adds the row that marks the playlist a player's TAG TRACK fills only when asked, and only over a playlist", () => {
    // rekordbox's own menu is the default: the row is this app's, as Generate
    // Stems is on a track's menu.
    const labels = (rows: readonly MenuRow<unknown>[]) => entriesOf(rows).map((e) => e.label);
    expect(labels(treeMenu("playlist"))).not.toContain("Add Tracks Tagged on Players");
    expect(labels(treeMenu("playlist", [], true, false)).slice(-2)).toEqual(["Add To Shortcut", "Add Tracks Tagged on Players"]);
    expect(entriesOf(treeMenu("playlist", [], true, false)).at(-1)?.action).toBe("tagFromPlayers");
    // Over the marked playlist the same row stops it.
    expect(labels(treeMenu("playlist", [], true, true)).at(-1)).toBe("Stop Adding Tracks Tagged on Players");
    expect(entriesOf(treeMenu("playlist", [], true, true)).at(-1)?.action).toBe("tagFromPlayers");
    // Its own group, after Add To Shortcut.
    const rows = treeMenu("playlist", [], true, false);
    expect(rows.at(-2)).toBe(SEPARATOR);
    // An intelligent playlist takes no track by hand, a folder and the
    // Playlists heading hold none.
    for (const kind of ["smartPlaylist", "folder", "collection"] as const) {
      expect(labels(treeMenu(kind, [], true, false))).not.toContain("Add Tracks Tagged on Players");
    }
  });

  it("adds this app's My Tag and newest-tracks rows at the foot of a menu only when asked", () => {
    const labels = (rows: readonly MenuRow<unknown>[]) => entriesOf(rows).map((e) => e.label);
    const own = ["Add My Tag to All Tracks", "Remove My Tag from All Tracks", "Create Newest Tracks Playlist"];
    // rekordbox's menus are the default, row for row.
    for (const kind of ["playlist", "smartPlaylist", "folder", "collection"] as const) {
      expect(labels(treeMenu(kind)).filter((label) => own.includes(label))).toEqual([]);
    }
    // Over a playlist, an intelligent playlist and a folder: the three rows in a group of their own,
    // after everything else.
    for (const kind of ["playlist", "smartPlaylist", "folder"] as const) {
      const rows = treeMenu(kind, [], true, undefined, true);
      expect(labels(rows).slice(-3)).toEqual(own);
      expect(entriesOf(rows).slice(-3).map((e) => e.action)).toEqual(["tagTracks", "untagTracks", "createNewestPlaylist"]);
      expect(rows.at(-4)).toBe(SEPARATOR);
    }
    // After the player's TAG TRACK row where there is one.
    expect(labels(treeMenu("playlist", [], true, false, true)).slice(-4)).toEqual(["Add Tracks Tagged on Players", ...own]);
    // The Playlists heading holds no track to tag: it only makes the list.
    const heading = treeMenu("collection", [], true, undefined, true);
    expect(labels(heading).slice(-1)).toEqual(["Create Newest Tracks Playlist"]);
    expect(labels(heading)).not.toContain("Add My Tag to All Tracks");
    expect(heading.at(-2)).toBe(SEPARATOR);
    // Nothing under it: no Sort Items, and the group still stands apart.
    expect(labels(treeMenu("collection", [], false, undefined, true))).toEqual([
      "Create New Playlist", "Create New Intelligent Playlist", "Create New Folder", "Create Newest Tracks Playlist",
    ]);
  });

  it("draws no cloud entry at all, rather than a greyed one", () => {
    const labels = entriesOf(treeMenu("playlist")).map((e) => e.label);
    expect(labels).not.toContain("Cloud Library Sync");
    expect(labels).not.toContain("Auto Upload");
    expect(labels).not.toContain("Batch Auto Upload setting");
    expect(labels).not.toContain("Collaborative playlist");
  });

  it("marks the entries that open a submenu", () => {
    const arrows = entriesOf(treeMenu("playlist")).filter((e) => e.submenu).map((e) => e.label);
    expect(arrows).toEqual(["Export Playlist", "Export a playlist to a file"]);
  });

  it("offers the rule editor on an intelligent playlist, and a shortcut's removal only on the shortcut", () => {
    // rekordbox 7.2.19 opens an intelligent playlist's menu with the editor
    // and a separator, ahead of Export Playlist (showTreeViewPopupMenu
    // @0x10011af90); the rest is a playlist's menu.
    const smart = treeMenu("smartPlaylist");
    expect(smart[0]).toEqual({ label: "Edit the Intelligent Playlist", action: "editSmartPlaylist" });
    expect(smart[1]).toBe(SEPARATOR);
    expect(smart.slice(2)).toEqual(treeMenu("playlist"));
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).not.toContain("Edit the Intelligent Playlist");
    // rekordbox 7.2.11 keeps "Add To Shortcut" on a playlist that is one
    // already; the shortcut's own menu is the one row that deletes it.
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).not.toContain("Remove from Shortcut");
    expect(entriesOf(shortcutMenu()).map((e) => e.label)).toEqual(["Delete Shortcut"]);
  });

  it("fills Add To Playlist and Export Track with what there is, and imports only loose files", () => {
    const rows = trackMenuFor(0, [{ id: "p1", name: "Sets › Warm Up" }], [{ id: "/Volumes/USB A", name: "USB A" }]);
    const add = entriesOf(rows).find((e) => e.label === "Add To Playlist");
    expect(add?.items && entriesOf(add.items).map((e) => e.action)).toEqual(["addToPlaylist:p1"]);
    const stick = entriesOf(rows).find((e) => e.label === "Export Track");
    expect(stick?.items && entriesOf(stick.items).map((e) => e.action)).toEqual(["exportTrack:/Volumes/USB A"]);
    // With nothing to offer, the arrows are greyed as before.
    const bare = entriesOf(trackMenuFor(0));
    expect(bare.find((e) => e.label === "Add To Playlist")?.items).toBeUndefined();
    const importRow = bare.find((e) => e.label === "Import To Collection") ?? { label: "", action: null };
    expect(enabled(importRow, OPEN)).toBe(false);
    expect(enabled(importRow, { ...OPEN, loose: true })).toBe(true);
    // Over a loose file, a track's writes are off and loading stays on.
    const lock = bare.find((e) => e.label === "Analysis Lock") ?? { label: "", action: null };
    expect(enabled(lock, { ...OPEN, loose: true })).toBe(false);
    const tagged = entriesOf(trackMenuFor(0, [], [], { tagList: true })).map((e) => e.label);
    expect(tagged).toContain("Remove from Tag List");
    expect(tagged).not.toContain("Remove from Playlist");
  });

  it("lists the connected sticks under Export Playlist and Export Folder, with no folder picker", () => {
    // #142: Export Playlist opened a folder picker. rekordbox's submenu is
    // the connected drives, one row each [OBS rekordbox 7, Winrig 2026-10-08].
    const sticks = [{ id: "E:\\", name: "USB" }, { id: "/Volumes/DJ STICK", name: "DJ STICK" }];
    for (const [kind, label] of [["playlist", "Export Playlist"], ["smartPlaylist", "Export Playlist"], ["folder", "Export Folder"]] as const) {
      const row = entriesOf(treeMenu(kind, sticks)).find((e) => e.label === label);
      expect(row?.submenu).toBe(true);
      expect(row?.action).toBeNull();
      expect(row?.items && entriesOf(row.items).map((e) => [e.label, e.action])).toEqual([
        ["USB", "exportTo:E:\\"],
        ["DJ STICK", "exportTo:/Volumes/DJ STICK"],
      ]);
      expect(enabled(row ?? { label, action: null }, OPEN)).toBe(true);
      // An export writes the stick, not the library: it stays live while
      // rekordbox holds the library.
      expect(enabled(row ?? { label, action: null }, { ...OPEN, readOnly: true })).toBe(true);
    }
    // With nothing connected the arrow is there and greyed, not a picker.
    const bare = entriesOf(treeMenu("playlist")).find((e) => e.label === "Export Playlist");
    expect(bare?.items).toBeUndefined();
    expect(enabled(bare ?? { label: "", action: null }, OPEN)).toBe(false);
  });

  it("a folder's menu is rekordbox's own: no artwork or file export, and Sort Items", () => {
    expect(entriesOf(treeMenu("folder")).map((e) => e.label)).toEqual([
      "Export Folder",
      "Create New Playlist",
      "Create New Intelligent Playlist",
      "Create New Folder",
      "Playlist display setting",
      "Rename Folder",
      "Delete Folder",
      "Sort Items",
      "Add To Shortcut",
    ]);
  });

  it("names rekordbox's submenu rows under Analysis Lock, Auto Load Hot Cue and Track information", () => {
    const rows = (label: string) => {
      const entry = entriesOf(TRACK_MENU).find((e) => e.label === label);
      return entry?.items ? entriesOf(entry.items).map((e) => e.label) : [];
    };
    expect(rows("Analysis Lock")).toEqual(["On", "Off"]);
    expect(rows("Auto Load Hot Cue")).toEqual(["Enable Auto Load Hot Cue", "Disable Auto Load Hot Cue"]);
    expect(rows("Track information")).toEqual(["Publish", "Do not publish"]);
    // Drawn but not done: the two KUVO rows and the two Auto Load rows.
    const lock = entriesOf(TRACK_MENU).find((e) => e.label === "Track information");
    expect(enabled(lock ?? { label: "", action: null }, OPEN)).toBe(false);
  });

  it("offers Create New Intelligent Playlist between the other two create rows, as rekordbox does", () => {
    // #151: the row was missing. rekordbox 7.2.19 draws it on the Playlists
    // heading, a folder, a playlist and an intelligent playlist, always
    // between Create New Playlist and Create New Folder
    // (showTreeViewPopupMenu @0x100119568 and @0x10011b0b8).
    for (const kind of ["collection", "folder", "playlist", "smartPlaylist"] as const) {
      const rows = entriesOf(treeMenu(kind));
      const at = rows.findIndex((e) => e.label === "Create New Intelligent Playlist");
      expect(rows[at - 1]?.label, kind).toBe("Create New Playlist");
      expect(rows[at]?.action, kind).toBe("createSmartPlaylist");
      expect(rows[at + 1]?.label, kind).toBe("Create New Folder");
      // It writes the library, so it is greyed while rekordbox holds it.
      expect(enabled(rows[at]!, OPEN), kind).toBe(true);
      expect(enabled(rows[at]!, { ...OPEN, readOnly: true }), kind).toBe(false);
    }
  });

  it("takes the node's own word for what is being deleted", () => {
    expect(entriesOf(treeMenu("folder")).map((e) => e.label)).toContain("Delete Folder");
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).toContain("Delete Playlist");
    expect(entriesOf(treeMenu("folder")).map((e) => e.label)).toContain("Rename Folder");
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).toContain("Rename Playlist");
    expect(entriesOf(treeMenu("folder")).map((e) => e.label)).toContain("Export Folder");
    expect(entriesOf(treeMenu("playlist")).map((e) => e.label)).toContain("Export Playlist");
  });
});

describe("enabled", () => {
  const entry = (label: string) =>
    entriesOf(TRACK_MENU).find((e) => e.label === label) ?? { label, action: null };

  it("greys what rekordbox has and this does not", () => {
    expect(enabled(entry("Load"), OPEN)).toBe(false);
    expect(enabled(entry("Get Info from iTunes"), OPEN)).toBe(false);
  });

  it("offers Analyze Track, and greys it while rekordbox holds the library", () => {
    expect(enabled(entry("Analyze Track"), OPEN)).toBe(true);
    expect(enabled(entry("Analyze Track"), { ...OPEN, readOnly: true })).toBe(false);
  });

  it("offers the stems rows over tracks only, and while rekordbox holds the library too", () => {
    for (const label of ["Generate Stems", "Remove Stems"]) {
      expect(enabled(entry(label), { ...OPEN, readOnly: true })).toBe(true);
      expect(enabled(entry(label), { ...OPEN, loose: true })).toBe(false);
    }
  });

  it("draws no cloud entry in the track menu either", () => {
    expect(entriesOf(TRACK_MENU).map((e) => e.label)).not.toContain("Cloud Library Sync");
  });

  it("greys removing from a playlist when the view is not one", () => {
    expect(enabled(entry("Remove from Playlist"), { ...OPEN, inPlaylist: false })).toBe(false);
    expect(enabled(entry("Remove from Playlist"), OPEN)).toBe(true);
  });

  it("greys showing a file that is not there", () => {
    expect(enabled(entry("Show in Finder"), { ...OPEN, hasFile: false })).toBe(false);
  });

  it("greys every write while rekordbox holds the library", () => {
    // The same rule the rest of the app follows: a refusal, not a race.
    const locked = { ...OPEN, readOnly: true };
    expect(enabled(entry("Remove from Playlist"), locked)).toBe(false);
    // Reading is still fine.
    expect(enabled(entry("Show information"), locked)).toBe(true);
  });
});

describe("the Explorer's track menu, against rekordbox's", () => {
  // rekordbox 7, right-clicking a file in the Explorer [OBS Winrig
  // 2026-10-08, issue #105]: a file the collection does not hold
  // (Music/RBX-ARTWORK-TEST, rekordbox-06-menu-not-imported.png) and one it
  // does (the sampler's 4-Floor Breaks Kit, rekordbox-17-menu-imported.png).
  // Live entries only; every other row was drawn greyed. Cloud Library Sync
  // is left out here on purpose, and Show in Explorer is Show in Finder.
  const REKORDBOX_LIVE = {
    loose: [
      "Import To Collection", "Add To Playlist", "Add To Tag List", "Reload Tag", "Get Info from iTunes",
      "Export Track", "Auto Load Hot Cue", "Reset DJ Play Count", "Show information", "Show in Finder",
      "Track information",
    ],
    imported: [
      "Analyze Track", "Analysis Lock", "Add To Playlist", "Add To Tag List", "Reload Tag",
      "Get Info from iTunes", "Export Track", "Auto Load Hot Cue", "Reset DJ Play Count",
      "Remove from Collection", "Show information", "Show in Finder", "Track information",
    ],
  };
  // Where this still differs, and why. In every view: rows this does not do
  // (iTunes, Auto Load, KUVO) and Load, which rekordbox greyed in its Export
  // layout. Over a loose file only: entries rekordbox leaves live whose effect
  // on a file outside the collection has not been observed [UNKNOWN].
  const EVERY_VIEW = ["Load", "Get Info from iTunes", "Auto Load Hot Cue", "Track information"];
  // Rows rekordbox does not have at all.
  const OURS = [
    "Generate Stems", "Remove Stems", "Calculate 10 Best Double Possibilities", "Calculate 10 Best Transition Possibilities",
  ];
  const LOOSE_UNOBSERVED = ["Add To Tag List", "Reload Tag", "Export Track", "Reset DJ Play Count", "Show information"];

  const rows = trackMenuFor(2, [{ id: "p1", name: "Warm Up" }], [{ id: "/Volumes/USB", name: "USB" }], { explorer: true });
  const explorer: MenuContext = { inPlaylist: false, inHistory: false, hasFile: true, readOnly: false };
  const live = (loose: boolean) =>
    entriesOf(rows).filter((e) => enabled(e, { ...explorer, loose })).map((e) => e.label);

  it("draws rekordbox's rows, with no Convert Memory Cues to Hot Cues", () => {
    expect(entriesOf(rows).map((e) => e.label)).toEqual([
      "Load", "Import To Collection", "Analyze Track", ...OURS, "Analysis Lock", "Add To Playlist", "Add To Tag List",
      "Reload Tag", "Get Info from iTunes", "Track Type", "Export Track", "Auto Load Hot Cue",
      "Reset DJ Play Count", "Add New Analysis Data", "Remove from Playlist", "Remove from Collection",
      "Remove from History", "Show information", "Show in Finder", "Track information",
    ]);
    expect(rows.filter((row) => row === SEPARATOR)).toHaveLength(7);
    // The rest of the browser keeps it, as rekordbox's Collection does.
    expect(entriesOf(trackMenuFor(2)).map((e) => e.label)).toContain("Convert Memory Cues to Hot Cues");
  });

  it("over an imported file, is a track's menu: the one rekordbox draws", () => {
    const differs = new Set([...EVERY_VIEW, ...OURS]);
    expect(live(false).filter((l) => !differs.has(l))).toEqual(
      REKORDBOX_LIVE.imported.filter((l) => !differs.has(l)),
    );
  });

  it("over a file the library does not hold, imports it and adds it to a playlist", () => {
    const differs = new Set([...EVERY_VIEW, ...LOOSE_UNOBSERVED]);
    expect(live(true).filter((l) => !differs.has(l))).toEqual(
      REKORDBOX_LIVE.loose.filter((l) => !differs.has(l)),
    );
    // Pinned so closing a gap is a deliberate edit here.
    expect(live(true).filter((l) => differs.has(l))).toEqual(["Load"]);
    const add = entriesOf(rows).find((e) => e.label === "Add To Playlist");
    expect(entriesOf(add?.items ?? []).every((e) => enabled(e, { ...explorer, loose: true }))).toBe(true);
    expect(enabled(add ?? { label: "", action: null }, { ...explorer, loose: true, readOnly: true })).toBe(false);
  });
});

describe("deckMenu", () => {
  const state = { waveformColor: "3band" as const, beatCount: "position" as const, waveformClick: true };

  it("is rekordbox's player menu, top to bottom, with its greyed entries", () => {
    const labels = entriesOf(deckMenu(state)).map((e) => e.label);
    expect(labels).toEqual([
      "Change waveform color", "Analyze Track", "Beat Count Display", "Export Track", "Export Loop As WAV",
      "Active Loop Playback", "Click on the waveform for PLAY and CUE",
    ]);
    const context = { inPlaylist: false, hasFile: true, readOnly: false };
    const live = entriesOf(deckMenu(state)).filter((e) => enabled(e, context)).map((e) => e.label);
    expect(live).toEqual([
      "Change waveform color", "Analyze Track", "Beat Count Display", "Click on the waveform for PLAY and CUE",
    ]);
  });

  it("ticks the choice in force in each submenu", () => {
    const rows = deckMenu({ ...state, waveformColor: "rgb", beatCount: "toMemoryBeats", waveformClick: false });
    const items = (label: string) => entriesOf(rows).find((e) => e.label === label)?.items ?? [];
    expect(entriesOf(items("Change waveform color")).map((e) => [e.label, e.checked ?? false]))
      .toEqual([["BLUE", false], ["RGB", true], ["3Band", false]]);
    expect(entriesOf(items("Beat Count Display")).filter((e) => e.checked).map((e) => e.label))
      .toEqual(["Count to the next MEMORY CUE (Beats)"]);
    expect(entriesOf(items("Click on the waveform for PLAY and CUE")).filter((e) => e.checked).map((e) => e.label))
      .toEqual(["Disable"]);
  });

  it("offers Analyze Track for the loaded track", () => {
    const entry = entriesOf(deckMenu(state)).find((e) => e.label === "Analyze Track");
    expect(entry?.action).toBe("analyse");
  });
});

describe("deleteKeyAction", () => {
  it("is the removal the list's own menu offers, as rekordbox's Delete key is (#136)", () => {
    expect(deleteKeyAction("collection")).toBe("removeFromCollection");
    expect(deleteKeyAction("playlist")).toBe("removeFromPlaylist");
    expect(deleteKeyAction("history")).toBe("removeFromHistory");
    expect(deleteKeyAction("tagList")).toBe("removeFromTagList");
  });

  it("does nothing where there is nothing to remove from", () => {
    for (const source of ["folder", "playlistFolder", "related"]) {
      expect(deleteKeyAction(source)).toBeNull();
    }
  });
});

describe("a stick's own library", () => {
  const live = <A extends string>(rows: readonly MenuRow<A>[], context: MenuContext = { inPlaylist: false, hasFile: false, readOnly: false }) =>
    entriesOf(rows).filter((e) => enabled(e, context)).map((e) => e.label);

  it("draws rekordbox 7.2.14's tree menus [OBS Winrig 2026-10-08], with the edits this app makes live", () => {
    expect(entriesOf(deviceTreeMenu("devicePlaylists")).map((e) => e.label)).toEqual([
      "Create New Playlist", "Create New Folder", "Import Folder", "Delete All", "Sort Items", "Add To Shortcut",
    ]);
    expect(live(deviceTreeMenu("devicePlaylists"))).toEqual(["Create New Playlist", "Create New Folder"]);
    expect(entriesOf(deviceTreeMenu("devicePlaylist")).map((e) => e.label)).toEqual([
      "Add Artwork", "Import Playlist", "Delete Playlist", "Export a playlist to a file", "Add To Shortcut",
    ]);
    expect(live(deviceTreeMenu("devicePlaylist"))).toEqual(["Import Playlist", "Delete Playlist"]);
    expect(entriesOf(deviceTreeMenu("devicePlaylist")).find((e) => e.label === "Import Playlist")?.action).toBe("deviceImportPlaylist");
    expect(live(deviceTreeMenu("deviceFolder"))).toEqual(["Create New Playlist", "Create New Folder", "Delete Folder"]);
  });

  it("greys every edit to a stick while rekordbox holds it or the stick is busy", () => {
    const busy = { inPlaylist: false, hasFile: false, readOnly: true };
    for (const kind of ["devicePlaylists", "deviceFolder", "devicePlaylist"] as const) {
      expect(live(deviceTreeMenu(kind), busy)).toEqual([]);
    }
    expect(live(deviceTrackMenu([{ id: "3", name: "Top List" }], true), { inPlaylist: true, hasFile: true, readOnly: true })).toEqual([]);
  });

  it("offers a library's playlists to its tracks, and Remove from Playlist only inside one", () => {
    const inAll = deviceTrackMenu([{ id: "3", name: "Top List" }], false);
    expect(entriesOf(inAll).map((e) => e.label)).toEqual([
      "Add To Playlist", "Delete Track", "Retrieve the waveform from collection", "Update Collection", "Show information",
    ]);
    const add = entriesOf(inAll)[0];
    expect(add?.items && entriesOf(add.items).map((e) => [e.label, e.action])).toEqual([["Top List", "deviceAddToPlaylist:3"]]);
    const open = { inPlaylist: true, hasFile: true, readOnly: false };
    expect(entriesOf(deviceTrackMenu([], true)).filter((e) => enabled(e, open)).map((e) => e.label)).toEqual(["Remove from Playlist"]);
    expect(entriesOf(deviceTrackMenu([], false)).some((e) => e.label === "Remove from Playlist")).toBe(false);
  });
});
