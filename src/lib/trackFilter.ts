/**
 * The track filter bar's state, and what it asks Rust for.
 *
 * The bar holds picks per column and a tick box that turns each column on.
 * Only ticked columns reach the backend, as `ViewSpec.filter`; the picks in
 * an unticked column are kept so ticking it again restores them, which is
 * what rekordbox does with its own.
 *
 * The My Tag columns work the same way, one per category: a chip is clicked
 * through three states (off, the track has the tag, the track has not) and
 * each column has its own AND / OR. The picks are tag ids, since two tags can
 * share a name.
 *
 * Nothing here touches a row: the value lists come from `filterValues`, and
 * the narrowing happens in `rbl-index`.
 */
import type { TrackFilter } from "@/ipc/types";

/**
 * The eight colour comments, in `ColorID` order (1 to 8).
 *
 * `[REF]` `djmdColor` on the reference library, read-only: `Commnt` Pink, Red,
 * Orange, Yellow, Green, Aqua, Blue, Purple under ids 1 to 8, in `SortKey`
 * order — the order the capture lists them in.
 */
export const COLOR_NAMES: readonly string[] =
  ["Pink", "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple"];

/** The `MASTER PLAYER ±` list: ±0% to ±6%, as the capture shows. */
export const TOLERANCES: readonly number[] = [0, 1, 2, 3, 4, 5, 6];

/** The rating rows: no stars through five. */
export const RATINGS: readonly number[] = [0, 1, 2, 3, 4, 5];

/**
 * How many tag columns the bar draws at least.
 *
 * rekordbox draws one per My Tag category and the reference library has four;
 * this pads the bar out to the capture when a library has fewer, and a
 * library with more gets a column for each.
 */
export const TAG_COLUMNS = 4;

/** One column's picks. An empty `values` is `All`. */
export interface PickedColumn<T> {
  enabled: boolean;
  values: T[];
}

/** One pick in a tag column: a tag, and whether the track must lack it. */
export interface TagPick {
  id: string;
  /** `true` keeps the tracks that do not carry the tag. */
  not: boolean;
}

/** A tag column: its tick box, its AND / OR switch and its picks. */
export interface TagColumn {
  enabled: boolean;
  /**
   * `true` is OR — a track passing any pick; `false` is AND — every pick.
   * A pick is a yes or a no about one tag, so `!minimal` or `warm` passes
   * a track that lacks `minimal` or has `warm`.
   */
  any: boolean;
  /** In the order they were picked. */
  picks: TagPick[];
}

/** What a column that was never touched holds. */
export const EMPTY_TAG_COLUMN: TagColumn = { enabled: false, any: false, picks: [] };

export interface FilterState {
  bpm: PickedColumn<number> & { tolerancePct: number };
  key: PickedColumn<string>;
  rating: PickedColumn<number>;
  color: PickedColumn<string>;
  tags: TagColumn[];
}

export const EMPTY_FILTER: FilterState = {
  bpm: { enabled: false, values: [], tolerancePct: 0 },
  key: { enabled: false, values: [] },
  rating: { enabled: false, values: [] },
  color: { enabled: false, values: [] },
  tags: Array.from({ length: TAG_COLUMNS }, () => ({ ...EMPTY_TAG_COLUMN, picks: [] })),
};

/** The nearest whole BPM, as the bar's list groups them. */
export function wholeBpm(bpmX100: number): number {
  return Math.round(bpmX100 / 100);
}

/**
 * What a click in a list does to its picks.
 *
 * A plain click picks that one value; with the toggle modifier it is added to
 * or taken out of the picks, so several can be picked. `null` is the `All`
 * row, which clears the picks.
 */
export function pick<T>(values: readonly T[], value: T | null, toggle: boolean): T[] {
  if (value === null) return [];
  if (!toggle) return [value];
  return values.includes(value) ? values.filter((v) => v !== value) : [...values, value];
}

/** Whether any column is ticked, which is when the bar narrows the list. */
export function isNarrowing(state: FilterState): boolean {
  return state.bpm.enabled || state.key.enabled || state.rating.enabled || state.color.enabled
    || state.tags.some((column) => column.enabled);
}

/** What a tag chip shows: not picked, the tracks must have it, or must lack it. */
export type TagState = "off" | "has" | "not";

/** How `id` stands in a column. */
export function tagState(column: TagColumn, id: string): TagState {
  const picked = column.picks.find((p) => p.id === id);
  if (!picked) return "off";
  return picked.not ? "not" : "has";
}

/**
 * What a click on a chip does to its column's picks: off, then the tracks
 * must have the tag, then must lack it, then off again. Other picks keep
 * their place.
 */
export function cycleTag(picks: readonly TagPick[], id: string): TagPick[] {
  const at = picks.findIndex((p) => p.id === id);
  if (at < 0) return [...picks, { id, not: false }];
  if (picks[at]?.not === false) return picks.map((p, i) => (i === at ? { id, not: true } : p));
  return picks.filter((_, i) => i !== at);
}

/**
 * The state with tag column `at` changed by `patch`. A library with more
 * categories than the bar draws by default has columns past the ones the
 * state starts with, which are added as they are first touched.
 */
export function withTagColumn(state: FilterState, at: number, patch: Partial<TagColumn>): FilterState {
  const tags = Array.from({ length: Math.max(state.tags.length, at + 1) }, (_, i) => state.tags[i] ?? EMPTY_TAG_COLUMN);
  return { ...state, tags: tags.map((column, i) => (i === at ? { ...column, ...patch } : column)) };
}

/**
 * The state without the picks of tags the library no longer has in that
 * column: a tag deleted since, or a category moved. A pick nobody can see
 * must not go on narrowing the list. The same state back when nothing goes,
 * so it can be handed to a setter without a render.
 */
export function pruneTagPicks(
  state: FilterState,
  categories: readonly { tags: readonly { id: string }[] }[],
): FilterState {
  let changed = false;
  const tags = state.tags.map((column, at) => {
    const held = new Set(categories[at]?.tags.map((tag) => tag.id));
    const picks = column.picks.filter((p) => held.has(p.id));
    if (picks.length === column.picks.length) return column;
    changed = true;
    return { ...column, picks };
  });
  return changed ? { ...state, tags } : state;
}

/**
 * The picks as the backend wants them, or `undefined` when nothing is ticked
 * so the view's key is the same as it was before the bar was opened.
 *
 * `masterBpmX100` is the master player's BPM if a deck is loaded; the ± list
 * is inert without one and the backend treats a ticked BPM column at `All`
 * as no constraint then. A ticked tag column with no pick is no constraint
 * either, and goes no further than the other columns at `All`.
 */
export function toSpecFilter(
  state: FilterState,
  masterBpmX100: number | null,
): TrackFilter | undefined {
  if (!isNarrowing(state)) return undefined;
  const out: TrackFilter = {};
  if (state.bpm.enabled) {
    out.bpm = {
      values: state.bpm.values,
      tolerancePct: state.bpm.tolerancePct,
      masterBpmX100: masterBpmX100 !== null && masterBpmX100 > 0 ? masterBpmX100 : null,
    };
  }
  // An `All` in a set column is no constraint from that column, so it is left
  // off the wire rather than sent as an empty set, which would match nothing.
  if (state.key.enabled && state.key.values.length > 0) out.keys = state.key.values;
  if (state.rating.enabled && state.rating.values.length > 0) out.ratings = state.rating.values;
  if (state.color.enabled && state.color.values.length > 0) out.colors = state.color.values;
  const tags = state.tags
    .filter((column) => column.enabled && column.picks.length > 0)
    .map((column) => ({ any: column.any, picks: column.picks.map(({ id, not }) => ({ id, not })) }));
  if (tags.length > 0) out.tags = tags;
  return Object.keys(out).length > 0 ? out : undefined;
}
