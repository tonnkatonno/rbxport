import { describe, expect, it } from "vitest";

import {
  EMPTY_FILTER, cycleTag, isNarrowing, pick, pruneTagPicks, tagState, toSpecFilter, wholeBpm, withTagColumn,
  type FilterState, type TagColumn,
} from "./trackFilter";

function withBpm(values: number[], tolerancePct = 0, enabled = true): FilterState {
  return { ...EMPTY_FILTER, bpm: { enabled, values, tolerancePct } };
}

describe("pick", () => {
  it("a plain click picks one value", () => {
    expect(pick([128, 130], 126, false)).toEqual([126]);
  });

  it("the toggle modifier adds and removes", () => {
    expect(pick([128], 130, true)).toEqual([128, 130]);
    expect(pick([128, 130], 128, true)).toEqual([130]);
  });

  it("All clears the picks either way", () => {
    expect(pick([128, 130], null, false)).toEqual([]);
    expect(pick([128, 130], null, true)).toEqual([]);
  });
});

describe("toSpecFilter", () => {
  it("sends nothing while no column is ticked", () => {
    const picked: FilterState = { ...withBpm([128], 2, false), key: { enabled: false, values: ["Fm"] } };
    expect(isNarrowing(picked)).toBe(false);
    expect(toSpecFilter(picked, 12800)).toBeUndefined();
  });

  it("carries a ticked BPM column with the master player's BPM", () => {
    expect(toSpecFilter(withBpm([128], 2), 12600)).toEqual({
      bpm: { values: [128], tolerancePct: 2, masterBpmX100: 12600 },
    });
    // No deck loaded: the ± list has nothing to centre on.
    expect(toSpecFilter(withBpm([], 2), null)?.bpm?.masterBpmX100).toBeNull();
    expect(toSpecFilter(withBpm([], 2), 0)?.bpm?.masterBpmX100).toBeNull();
  });

  it("leaves a ticked set column at All off the wire", () => {
    const state: FilterState = {
      ...EMPTY_FILTER,
      key: { enabled: true, values: [] },
      rating: { enabled: true, values: [5] },
      color: { enabled: true, values: ["Red", "Aqua"] },
    };
    expect(toSpecFilter(state, null)).toEqual({ ratings: [5], colors: ["Red", "Aqua"] });
    // Every ticked column at All is no filter at all.
    expect(toSpecFilter({ ...EMPTY_FILTER, key: { enabled: true, values: [] } }, null)).toBeUndefined();
  });
});

describe("wholeBpm", () => {
  it("rounds to the nearest whole number", () => {
    expect(wholeBpm(12798)).toBe(128);
    expect(wholeBpm(12850)).toBe(129);
    expect(wholeBpm(0)).toBe(0);
  });
});

describe("My Tag columns", () => {
  const column = (patch: Partial<TagColumn>): TagColumn => ({ enabled: true, any: false, picks: [], ...patch });
  const withColumns = (...tags: TagColumn[]): FilterState => ({ ...EMPTY_FILTER, tags });

  it("a chip is clicked through has, has not and off, the other picks staying where they are", () => {
    const once = cycleTag([{ id: "7", not: false }], "9");
    expect(once).toEqual([{ id: "7", not: false }, { id: "9", not: false }]);
    const twice = cycleTag(once, "7");
    expect(twice).toEqual([{ id: "7", not: true }, { id: "9", not: false }]);
    expect(cycleTag(twice, "7")).toEqual([{ id: "9", not: false }]);
  });

  it("says how a tag stands in a column", () => {
    const picked = column({ picks: [{ id: "1", not: false }, { id: "2", not: true }] });
    expect(["1", "2", "3"].map((id) => tagState(picked, id))).toEqual(["has", "not", "off"]);
  });

  it("sends each ticked column with picks, by id, with its AND / OR and the negations", () => {
    const state = withColumns(
      column({ any: true, picks: [{ id: "10", not: false }, { id: "11", not: true }] }),
      column({ picks: [{ id: "20", not: true }] }),
    );
    expect(isNarrowing(state)).toBe(true);
    expect(toSpecFilter(state, null)).toEqual({
      tags: [
        { any: true, picks: [{ id: "10", not: false }, { id: "11", not: true }] },
        { any: false, picks: [{ id: "20", not: true }] },
      ],
    });
  });

  it("leaves a column with no pick, and one that is not ticked, off the wire", () => {
    const picked = [{ id: "10", not: true }];
    expect(toSpecFilter(withColumns(column({})), null)).toBeUndefined();
    // Ticked but at All is still a ticked column, as for the other lists.
    expect(isNarrowing(withColumns(column({})))).toBe(true);
    // Not ticked: the picks are kept for ticking it again, and not sent.
    const off = withColumns(column({ enabled: false, picks: picked }));
    expect(isNarrowing(off)).toBe(false);
    expect(toSpecFilter(off, null)).toBeUndefined();
    expect(off.tags[0]?.picks).toEqual(picked);
  });

  it("combines with the other columns", () => {
    const state: FilterState = {
      ...withColumns(column({ picks: [{ id: "10", not: true }] })),
      rating: { enabled: true, values: [5] },
    };
    expect(toSpecFilter(state, null)).toEqual({ ratings: [5], tags: [{ any: false, picks: [{ id: "10", not: true }] }] });
  });

  it("adds the columns past the four the bar starts with when they are first touched", () => {
    const next = withTagColumn(EMPTY_FILTER, 5, { enabled: true, picks: [{ id: "1", not: false }] });
    expect(next.tags).toHaveLength(6);
    expect(next.tags[5]?.picks).toEqual([{ id: "1", not: false }]);
    expect(next.tags[4]?.enabled).toBe(false);
    // The ones before it are the ones they were.
    expect(next.tags.slice(0, 4)).toEqual(EMPTY_FILTER.tags);
  });

  it("drops the picks of a tag the column no longer has, and returns the same state when nothing goes", () => {
    const state = withColumns(
      column({ picks: [{ id: "10", not: false }, { id: "11", not: true }] }),
      column({ picks: [{ id: "20", not: false }] }),
    );
    const categories = [{ tags: [{ id: "10" }] }, { tags: [{ id: "20" }, { id: "21" }] }];
    const pruned = pruneTagPicks(state, categories);
    expect(pruned.tags.map((c) => c.picks)).toEqual([[{ id: "10", not: false }], [{ id: "20", not: false }]]);
    expect(pruneTagPicks(pruned, categories)).toBe(pruned);
    // A tag moved to another category's column is not that column's.
    expect(pruneTagPicks(pruned, [{ tags: [] }, { tags: [{ id: "10" }, { id: "20" }] }]).tags.map((c) => c.picks))
      .toEqual([[], [{ id: "20", not: false }]]);
  });
});
