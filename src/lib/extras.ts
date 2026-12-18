/**
 * The `extras` folder: the top-level folder the lists that are made for the
 * user live in, first of the top level above their own lists. The newest
 * tracks list goes there, and the double-drop searcher puts what it
 * generates there through the local API, which makes the folder first of the
 * top level in the same way (see `local_api.rs`).
 */
import { TREE_ROOT, type Backend, type SmartRule, type TreeNode } from "@/ipc/types";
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
 * The rule of the Newest list made at start: every track the tag does not
 * mark, as Create Newest Tracks Playlist leaves it. With no such tag in the
 * library yet, every track added after 1970: a rule with no conditions
 * admits nothing, and this one admits all that have a day added.
 */
export function newestRule(tagId: string | undefined): SmartRule {
  return {
    logic: "all",
    conditions: [
      tagId === undefined
        ? { property: "stockDate", operator: "3", left: "1970-01-01", right: "", unit: "" }
        : { property: "myTag", operator: "9", left: tagId, right: "", unit: "" },
    ],
  };
}

/** What `keepNewestList` found and did. `said` is the note for the status bar. */
export type NewestOutcome =
  | { kind: "present" }
  | { kind: "moved"; id: string; said: string }
  | { kind: "made"; id: string; said: string };

/**
 * Makes sure `extras` holds a list called Newest: the one Create Newest
 * Tracks Playlist made earlier somewhere else, moved in (an intelligent
 * playlist of that name that is listed newest first, `marked` by id), or a
 * new one when there is none. Anything of that name already in `extras`,
 * of any kind, is left as it is.
 *
 * The caller lists the new list newest first once the tree has it, with the
 * id this answers.
 */
export async function keepNewestList(
  backend: Pick<Backend, "playlistTree" | "trackLookups" | "edits">,
  marked: readonly string[],
): Promise<NewestOutcome> {
  const tree = await backend.playlistTree();
  if (findInExtras(tree, NEWEST_LIST) !== null) return { kind: "present" };

  const own = tree.find((node) => node.kind === "smartPlaylist" && isNamed(node, NEWEST_LIST) && marked.includes(node.id));
  const extras = await ensureExtras(backend);
  if (own !== undefined) {
    await backend.edits.movePlaylist(own.id, extras, 0);
    return { kind: "moved", id: own.id, said: `Moved ${own.name} into the ${EXTRAS_FOLDER} folder.` };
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
