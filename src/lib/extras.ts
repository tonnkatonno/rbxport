/**
 * The `extras` folder: the top-level folder the lists that are made for the
 * user live in, first of the top level above their own lists. The newest
 * tracks list goes there, and the double-drop searcher puts what it
 * generates there through the local API, which makes the folder first of the
 * top level in the same way (see `local_api.rs`).
 */
import { TREE_ROOT, type Backend, type TreeNode } from "@/ipc/types";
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
