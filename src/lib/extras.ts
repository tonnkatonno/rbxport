/**
 * The `extras` folder: the top-level folder the lists that are made for the
 * user live in, first of the top level above their own lists. The newest
 * tracks list goes there, and the double-drop searcher puts what it
 * generates there through the local API, which makes the folder first of the
 * top level in the same way (see `local_api.rs`).
 */
import { TREE_ROOT, type Backend, type SmartCondition, type SmartRule, type TreeNode } from "@/ipc/types";
import { findTags } from "@/lib/myTags";
import { childrenOf } from "@/lib/tree";

export const EXTRAS_FOLDER = "extras";

const isNamed = (node: TreeNode, name: string): boolean => node.name.trim().toLowerCase() === name.trim().toLowerCase();

/** The folder called `extras` at the top level, whatever its case, or `null`. */
export function findExtras(tree: readonly TreeNode[]): TreeNode | null {
  return childrenOf(tree, TREE_ROOT).find((node) => node.kind === "folder" && isNamed(node, EXTRAS_FOLDER)) ?? null;
}

/** What is in `extras` under `name`, whatever its case: a list or folder of that name, or `null`. */
export function findInExtras(tree: readonly TreeNode[], name: string): TreeNode | null {
  const extras = findExtras(tree);
  if (extras === null) return null;
  return childrenOf(tree, extras.id).find((node) => isNamed(node, name)) ?? null;
}

/**
 * The id of the `extras` folder, made first of the top level when there is
 * none. The backend answers an edit with the generation and not the id, so
 * the new folder is the one the tree gained.
 */
export async function ensureExtras(backend: Pick<Backend, "playlistTree" | "edits">): Promise<string> {
  const found = findExtras(await backend.playlistTree());
  if (found !== null) return found.id;
  await backend.edits.createFolder(EXTRAS_FOLDER, TREE_ROOT);
  const made = findExtras(await backend.playlistTree());
  if (made === null) throw new Error("The extras folder could not be made.");
  await backend.edits.movePlaylist(made.id, TREE_ROOT, 0);
  return made.id;
}

/** The name of the list of the newest tracks, and of the My Tag it leaves out. */
export const NEWEST_LIST = "Newest";
export const NEWEST_TAG = "minimal";

/**
 * "Time is greater than 10": a track of ten seconds or less is not music. The
 * double-drop searcher puts one-second silent marker tracks in the library
 * (`DUPLA 33%`, `vege`) for the players' lists, and they are the newest tracks
 * the day they are made, so without this they head a list that is newest first.
 */
export const NOT_SHORT: SmartCondition = { property: "duration", operator: "3", left: "10", right: "", unit: "" };

/**
 * The rule of the Newest list made at start: every track the tag does not
 * mark, as Create Newest Tracks Playlist leaves it, and longer than a marker.
 * With no such tag in the library yet, every track added after 1970 in its
 * place: a rule with no conditions admits nothing, and this one admits all
 * that have a day added.
 */
export function newestRule(tagId: string | undefined): SmartRule {
  return {
    logic: "all",
    conditions: [
      tagId === undefined
        ? { property: "stockDate", operator: "3", left: "1970-01-01", right: "", unit: "" }
        : { property: "myTag", operator: "9", left: tagId, right: "", unit: "" },
      NOT_SHORT,
    ],
  };
}

/**
 * Whether a rule is what Create Newest Tracks Playlist made before it left
 * out the short tracks: one condition, a My Tag the track does not have. A
 * rule that was changed in any other way is somebody's own.
 */
export function isOldNewestRule(rule: SmartRule): boolean {
  const [only] = rule.conditions;
  return rule.logic === "all" && rule.conditions.length === 1 && only?.property === "myTag" && only.operator === "9";
}

/** What `keepNewestList` found and did. `said` is the note for the status bar. */
export type NewestOutcome =
  | { kind: "present" }
  | { kind: "updated"; id: string; said: string }
  | { kind: "moved"; id: string; said: string }
  | { kind: "made"; id: string; said: string };

const LEFT_OUT = `Newest now leaves out tracks of ${NOT_SHORT.left} seconds or less.`;

/**
 * Adds "Time is greater than 10" to a Newest list whose rule is still the old
 * one, so the one the user already has stops showing the marker tracks. The
 * words for the status bar when it did, `null` when the rule is anything else.
 */
async function leaveOutShortTracks(
  backend: Pick<Backend, "smartRule" | "edits">,
  node: TreeNode,
): Promise<string | null> {
  if (node.kind !== "smartPlaylist") return null;
  let rule: SmartRule;
  try {
    rule = await backend.smartRule(node.id);
  } catch {
    return null;
  }
  if (!isOldNewestRule(rule)) return null;
  await backend.edits.setSmartRule(node.id, { ...rule, conditions: [...rule.conditions, NOT_SHORT] });
  return LEFT_OUT;
}

/**
 * Makes sure `extras` holds a list called Newest: the one Create Newest
 * Tracks Playlist made earlier somewhere else, moved in (an intelligent
 * playlist of that name that is listed newest first, `marked` by id), or a
 * new one when there is none. Anything of that name already in `extras`,
 * of any kind, is left as it is, except that a Newest list with the rule
 * Create Newest Tracks Playlist made at first gets the short tracks left out.
 *
 * The caller lists the new list newest first once the tree has it, with the
 * id this answers.
 */
export async function keepNewestList(
  backend: Pick<Backend, "playlistTree" | "trackLookups" | "smartRule" | "edits">,
  marked: readonly string[],
): Promise<NewestOutcome> {
  const tree = await backend.playlistTree();
  const inside = findInExtras(tree, NEWEST_LIST);
  if (inside !== null) {
    const said = await leaveOutShortTracks(backend, inside);
    return said === null ? { kind: "present" } : { kind: "updated", id: inside.id, said };
  }

  const own = tree.find((node) => node.kind === "smartPlaylist" && isNamed(node, NEWEST_LIST) && marked.includes(node.id));
  const extras = await ensureExtras(backend);
  if (own !== undefined) {
    await backend.edits.movePlaylist(own.id, extras, 0);
    const left = await leaveOutShortTracks(backend, own);
    return { kind: "moved", id: own.id, said: `Moved ${own.name} into the ${EXTRAS_FOLDER} folder.${left === null ? "" : ` ${left}`}` };
  }

  let tag: string | undefined;
  try {
    tag = findTags((await backend.trackLookups()).myTagCategories, NEWEST_TAG)[0]?.id;
  } catch {
    // Made without it: the rule can be changed in the editor.
  }
  const before = new Set((await backend.playlistTree()).map((node) => node.id));
  await backend.edits.createSmartPlaylist(NEWEST_LIST, extras, newestRule(tag));
  // The backend answers an edit with the generation and not the id: the new
  // list is the intelligent playlist the tree gained.
  const after = await backend.playlistTree();
  const made = after.find((node) => node.kind === "smartPlaylist" && !before.has(node.id));
  if (made === undefined) throw new Error("The Newest list could not be found after it was made.");
  if (childrenOf(after, extras).length > 1) await backend.edits.movePlaylist(made.id, extras, 0);
  const said = tag === undefined
    ? `Created ${NEWEST_LIST} in the ${EXTRAS_FOLDER} folder. No My Tag called ${NEWEST_TAG} yet, so it lists every track; edit its rule once you have tagged them.`
    : `Created ${NEWEST_LIST} in the ${EXTRAS_FOLDER} folder.`;
  return { kind: "made", id: made.id, said };
}
