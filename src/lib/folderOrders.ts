/**
 * The folders of playlists kept in an order (Order by in the tree's menu), as plain data over the preference
 * `djSystem.folderOrders`: a folder's id (`root` for the Playlists heading) and the order it is kept in.
 *
 * Fork only. The choice is this app's own, kept in its preferences and told to the backend, which keeps each folder in its
 * order as lists come and go in it. What these functions do is the bookkeeping of the marks; putting a folder in order is the
 * backend's (`order_playlist_items`, and the check after every write).
 */
import { TREE_ROOT, type FolderOrder, type TreeNode } from "@/ipc/types";

export type FolderOrders = Readonly<Record<string, FolderOrder>>;

/** `orders`, with `folder` kept in `order`. */
export function keptInOrder(orders: FolderOrders, folder: string, order: FolderOrder): Record<string, FolderOrder> {
  return { ...orders, [folder]: order };
}

/** `orders`, with `folder` kept in none: the lists stay where they are. */
export function keptInNoOrder(orders: FolderOrders, folder: string): Record<string, FolderOrder> {
  return Object.fromEntries(Object.entries(orders).filter(([id]) => id !== folder));
}

/**
 * The orders that still name a folder of `tree`. Folders deleted since, or in a library other than the one they were chosen in,
 * leave marks that name nothing; the Playlists heading is always there. `orders` itself when nothing goes, so a caller can tell
 * by identity whether there is anything to store.
 */
export function ordersOfFoldersThere(orders: FolderOrders, tree: readonly Pick<TreeNode, "id" | "kind">[]): FolderOrders {
  const folders = new Set(tree.filter((node) => node.kind === "folder").map((node) => node.id));
  const alive = Object.entries(orders).filter(([id]) => id === TREE_ROOT || folders.has(id));
  return alive.length === Object.keys(orders).length ? orders : Object.fromEntries(alive);
}
