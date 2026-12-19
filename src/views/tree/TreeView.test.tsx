/** @vitest-environment jsdom */
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { TREE_ROOT, type TreeNode } from "@/ipc/types";
import { TreeView } from "./TreeView";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const playlist: TreeNode = {
  id: "devlib:pdb:node:7:/Volumes/TEST", name: "Set", kind: "devicePlaylist", depth: 0, childCount: 1,
};

function render(canDropToDevicePlaylists: boolean, onDropDeviceTracks: (node: TreeNode) => void) {
  act(() => root.render(<TreeView
    nodes={[playlist]}
    selectedId={playlist.id}
    onSelect={() => {}}
    dragging
    canDropToDevicePlaylists={canDropToDevicePlaylists}
    onDropDeviceTracks={onDropDeviceTracks}
  />));
}

describe("TreeView device playlist drops", () => {
  it("accepts a collection track drag and routes the exact device playlist", () => {
    const dropped = vi.fn();
    render(true, dropped);
    const row = host.querySelector("[data-device-track-drop]");
    expect(row).not.toBeNull();

    const over = new Event("dragover", { bubbles: true, cancelable: true });
    Object.defineProperty(over, "dataTransfer", { value: { dropEffect: "none", types: [] } });
    act(() => { row?.dispatchEvent(over); });
    expect(over.defaultPrevented).toBe(true);
    expect((over as DragEvent).dataTransfer?.dropEffect).toBe("copy");

    act(() => { row?.dispatchEvent(new Event("drop", { bubbles: true, cancelable: true })); });
    expect(dropped).toHaveBeenCalledWith(playlist);
  });

  it("does not expose a device playlist as a target for device row ids", () => {
    const dropped = vi.fn();
    act(() => root.render(<TreeView
      nodes={[playlist]}
      selectedId={playlist.id}
      onSelect={() => {}}
      dragging
      canDropToDevicePlaylists={false}
      onDropDeviceTracks={dropped}
    />));
    const row = host.querySelector("[data-kind='devicePlaylist']");
    expect(row?.hasAttribute("data-device-track-drop")).toBe(false);
    const over = new Event("dragover", { bubbles: true, cancelable: true });
    Object.defineProperty(over, "dataTransfer", { value: { dropEffect: "none", types: [] } });
    act(() => { row?.dispatchEvent(over); });
    expect(over.defaultPrevented).toBe(false);
    act(() => { row?.dispatchEvent(new Event("drop", { bubbles: true, cancelable: true })); });
    expect(dropped).not.toHaveBeenCalled();
  });
});

describe("TreeView playlist marked for a player's TAG TRACK", () => {
  const list: TreeNode = { id: "900000", name: "Set", kind: "playlist", depth: 0, childCount: 1 };
  const other: TreeNode = { id: "900001", name: "Warm up", kind: "playlist", depth: 0, childCount: 1 };
  const openMenu = (name: string) => {
    const target = [...host.querySelectorAll("[data-kind='playlist']")].find((element) => element.textContent?.includes(name));
    act(() => { target?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 8, clientY: 8 })); });
  };
  const row = (label: string) => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')]
    .find((item) => item.textContent?.includes(label));

  it("badges only the marked playlist", () => {
    act(() => root.render(<TreeView nodes={[list, other]} selectedId={list.id} onSelect={() => {}}
      tagPlaylistId={other.id} onTagFromPlayers={() => {}} />));
    const badges = [...host.querySelectorAll("[data-kind='playlist']")].map((element) => element.textContent?.includes("TAG"));
    expect(badges).toEqual([false, true]);
  });

  it("marks a playlist from its menu, and offers to stop over the marked one", () => {
    const marked = vi.fn();
    act(() => root.render(<TreeView nodes={[list, other]} selectedId={list.id} onSelect={() => {}}
      tagPlaylistId={other.id} onTagFromPlayers={marked} />));
    openMenu("Set");
    expect(row("Stop Adding Tracks Tagged on Players")).toBeUndefined();
    act(() => row("Add Tracks Tagged on Players")?.click());
    expect(marked).toHaveBeenCalledWith(list);

    openMenu("Warm up");
    expect(row("Add Tracks Tagged on Players")).toBeUndefined();
    act(() => row("Stop Adding Tracks Tagged on Players")?.click());
    expect(marked).toHaveBeenLastCalledWith(other);
  });

  it("leaves rekordbox's menu alone where nothing takes the choice", () => {
    act(() => root.render(<TreeView nodes={[list]} selectedId={list.id} onSelect={() => {}} />));
    openMenu("Set");
    expect(row("Add To Shortcut")).toBeDefined();
    expect(row("Add Tracks Tagged on Players")).toBeUndefined();
  });
});

describe("TreeView drags near the pane's edge", () => {
  const NODE_DRAG = "application/x-rbx-tree-node";
  const ROW_H = 25;
  const PANE_TOP = 100;
  const PANE_H = 300;
  const heading: TreeNode = { id: "playlists", name: "Playlists", kind: "collection", depth: 0 };
  const sets = (count: number): TreeNode[] => Array.from({ length: count }, (_, i) => ({
    id: String(1000 + i), name: `Set ${String(i)}`, kind: "playlist" as const, depth: 1, childCount: 1,
  }));
  const rect = (top: number, bottom: number) =>
    ({ top, bottom, left: 0, right: 200, width: 200, height: bottom - top, x: 0, y: top, toJSON: () => ({}) });

  /**
   * jsdom has no layout, so the pane gets one: a 300px window at y=100 over
   * rows 25px tall, scrolled by `scrollTop` like a real box (clamped to its
   * content), with the rows and the point-to-row lookup following it.
   */
  function layOut(content: number) {
    const pane = host.querySelector<HTMLElement>("[role='tree']");
    if (!pane) throw new Error("no pane");
    let scrollTop = 0;
    Object.defineProperty(pane, "clientHeight", { configurable: true, value: PANE_H });
    Object.defineProperty(pane, "scrollTop", {
      configurable: true,
      get: () => scrollTop,
      set: (value: number) => { scrollTop = Math.min(Math.max(value, 0), content - PANE_H); },
    });
    pane.getBoundingClientRect = () => rect(PANE_TOP, PANE_TOP + PANE_H);
    const rows = [...host.querySelectorAll<HTMLElement>("[role='treeitem']")];
    rows.forEach((row, i) => {
      row.getBoundingClientRect = () => {
        const top = PANE_TOP + i * ROW_H - scrollTop;
        return rect(top, top + ROW_H);
      };
    });
    document.elementFromPoint = (_x: number, y: number) => rows[Math.floor((y - PANE_TOP + scrollTop) / ROW_H)] ?? null;
    return { pane, rows, scrollTop: () => scrollTop };
  }

  /** A drag event as WebKit sends it: the pointer, and the types the drag carries. */
  function drag(type: string, at: { x?: number; y?: number; types?: string[]; related?: Element | null } = {}) {
    const event = new MouseEvent(type, {
      bubbles: true, cancelable: true, clientX: at.x ?? 50, clientY: at.y ?? 0, relatedTarget: at.related ?? null,
    });
    Object.defineProperty(event, "dataTransfer", {
      value: {
        dropEffect: "none", effectAllowed: "none", types: at.types ?? [], files: [],
        setData: () => {}, getData: () => "",
      },
    });
    return event;
  }

  const renderTree = (nodes: readonly TreeNode[], props: Partial<React.ComponentProps<typeof TreeView>> = {}) =>
    act(() => root.render(<TreeView nodes={nodes} selectedId={null} onSelect={() => {}} {...props} />));

  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    Reflect.deleteProperty(document, "elementFromPoint");
  });

  // Rows 0..39 stand 25px apart from the pane's top, the heading first.
  const LONG = [heading, ...sets(40)];
  const CONTENT = LONG.length * ROW_H;

  it("scrolls a node's pane while it rests near the bottom edge, a step every 100ms", () => {
    const onMoveNode = vi.fn();
    renderTree(LONG, { onMoveNode });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });

    // 5px above the pane's bottom edge: 25px into the 30px zone.
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 395, types: [NODE_DRAG] })); });
    expect(scrollTop()).toBe(25);
    // The pointer is still, and no `dragover` follows (WebKitGTK sends none): the timer carries on.
    act(() => { vi.advanceTimersByTime(100); });
    expect(scrollTop()).toBe(50);
    act(() => { vi.advanceTimersByTime(300); });
    expect(scrollTop()).toBe(125);
  });

  it("scrolls up from the top edge, and not at all in the middle of the pane", () => {
    renderTree(LONG, { onMoveNode: vi.fn() });
    const { rows, pane, scrollTop } = layOut(CONTENT);
    pane.scrollTop = 500;
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });

    act(() => { rows[20]?.dispatchEvent(drag("dragover", { y: 250, types: [NODE_DRAG] })); });
    act(() => { vi.advanceTimersByTime(500); });
    expect(scrollTop()).toBe(500);
    expect(vi.getTimerCount()).toBe(0);

    // 10px below the top edge: 20px into the zone, upwards.
    act(() => { rows[20]?.dispatchEvent(drag("dragover", { y: 110, types: [NODE_DRAG] })); });
    expect(scrollTop()).toBe(480);
    act(() => { vi.advanceTimersByTime(100); });
    expect(scrollTop()).toBe(460);
  });

  it("is moved by dragenter, which WebKit sends instead of dragover when the pointer crosses into another row", () => {
    renderTree(LONG, { onMoveNode: vi.fn() });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[12]?.dispatchEvent(drag("dragenter", { y: 395, types: [NODE_DRAG], related: rows[11] ?? null })); });
    expect(scrollTop()).toBe(25);
  });

  it("stops at the end of the list, with nothing left running", () => {
    renderTree(LONG, { onMoveNode: vi.fn() });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 400, types: [NODE_DRAG] })); });
    act(() => { vi.advanceTimersByTime(100 * 100); });
    expect(scrollTop()).toBe(CONTENT - PANE_H);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops when the pointer leaves the pane, but not when it only crosses from row to row", () => {
    renderTree(LONG, { onMoveNode: vi.fn() });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 395, types: [NODE_DRAG] })); });
    expect(scrollTop()).toBe(25);

    act(() => { rows[11]?.dispatchEvent(drag("dragleave", { related: rows[12] ?? null })); });
    act(() => { vi.advanceTimersByTime(100); });
    expect(scrollTop()).toBe(50);

    act(() => { rows[12]?.dispatchEvent(drag("dragleave", { related: document.body })); });
    act(() => { vi.advanceTimersByTime(500); });
    expect(scrollTop()).toBe(50);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops when the drag is dropped or ends, wherever that is", () => {
    renderTree(LONG, { onMoveNode: vi.fn() });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 395, types: [NODE_DRAG] })); });
    act(() => { document.body.dispatchEvent(drag("drop")); });
    act(() => { vi.advanceTimersByTime(300); });
    expect(scrollTop()).toBe(25);

    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 396, types: [NODE_DRAG] })); });
    expect(scrollTop()).toBe(51);
    act(() => { rows[1]?.dispatchEvent(drag("dragend")); });
    act(() => { vi.advanceTimersByTime(300); });
    expect(scrollTop()).toBe(51);
  });

  it("scrolls for a node picked up in the other tree, which this tree holds no move for", () => {
    renderTree(LONG);
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 395, types: [NODE_DRAG, "text/plain"] })); });
    expect(scrollTop()).toBe(25);
    expect(host.querySelector("[data-move]")).toBeNull();
  });

  it("scrolls for tracks being dragged, and for no other drag", () => {
    renderTree(LONG, { dragging: true, onDropTracks: vi.fn() });
    const { rows, scrollTop } = layOut(CONTENT);
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 395, types: ["text/plain"] })); });
    expect(scrollTop()).toBe(25);
    act(() => { document.body.dispatchEvent(drag("dragend")); });

    renderTree(LONG, { dragging: false });
    act(() => { rows[12]?.dispatchEvent(drag("dragover", { y: 396, types: ["Files"] })); });
    act(() => { vi.advanceTimersByTime(300); });
    expect(scrollTop()).toBe(25);
  });

  it("moves the node's marker onto the row that scrolled under the pointer, and the drop lands there", () => {
    const onMoveNode = vi.fn();
    renderTree(LONG, { onMoveNode });
    const { rows } = layOut(CONTENT);
    const moved = LONG[1];
    act(() => { rows[1]?.dispatchEvent(drag("dragstart")); });

    // Over the lower half of row 11, at the bottom edge: the pointer's own row takes the line first,
    // and the step it starts scrolls row 12 under the pointer, which is where the line is left.
    act(() => { rows[11]?.dispatchEvent(drag("dragover", { y: 395, types: [NODE_DRAG] })); });
    expect(rows[12]?.dataset.move).toBe("below");
    expect(rows[11]?.dataset.move).toBeUndefined();

    // The pointer rests and the list goes on moving under it: the line goes on with it.
    act(() => { vi.advanceTimersByTime(100); });
    expect(rows[13]?.dataset.move).toBe("below");
    expect(rows[12]?.dataset.move).toBeUndefined();

    // The drop is delivered to the row last entered, as WebKit does, and lands where the line is.
    act(() => { rows[11]?.dispatchEvent(drag("drop", { y: 395, types: [NODE_DRAG] })); });
    expect(onMoveNode).toHaveBeenCalledTimes(1);
    expect(onMoveNode).toHaveBeenCalledWith(moved, TREE_ROOT, 12);
  });

  it("still takes a drop into a folder from its middle, and above or below a playlist by its halves", () => {
    const folder: TreeNode = { id: "f", name: "Gigs", kind: "folder", depth: 1 };
    const nodes: TreeNode[] = [heading, folder, ...sets(3)];
    const moved = nodes[3];
    const onMoveNode = vi.fn();
    renderTree(nodes, { onMoveNode });
    const { rows } = layOut(CONTENT);

    // Row 1 is the folder, at y=125..150: its middle takes the node in, its outer thirds sit alongside.
    act(() => { rows[3]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[1]?.dispatchEvent(drag("dragover", { y: 137, types: [NODE_DRAG] })); });
    expect(rows[1]?.dataset.move).toBe("into");
    act(() => { rows[1]?.dispatchEvent(drag("drop", { y: 137, types: [NODE_DRAG] })); });
    expect(onMoveNode).toHaveBeenLastCalledWith(moved, "f", 0);

    // Row 2 is a playlist at y=150..175: the upper half is above it.
    act(() => { rows[3]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[2]?.dispatchEvent(drag("dragover", { y: 155, types: [NODE_DRAG] })); });
    expect(rows[2]?.dataset.move).toBe("above");
    act(() => { rows[2]?.dispatchEvent(drag("drop", { y: 155, types: [NODE_DRAG] })); });
    expect(onMoveNode).toHaveBeenLastCalledWith(moved, TREE_ROOT, 1);

    // And the lower half is below it.
    act(() => { rows[3]?.dispatchEvent(drag("dragstart")); });
    act(() => { rows[2]?.dispatchEvent(drag("dragover", { y: 170, types: [NODE_DRAG] })); });
    expect(rows[2]?.dataset.move).toBe("below");
    act(() => { rows[2]?.dispatchEvent(drag("drop", { y: 170, types: [NODE_DRAG] })); });
    expect(onMoveNode).toHaveBeenLastCalledWith(moved, TREE_ROOT, 2);
  });
});

describe("TreeView rows of this app's own", () => {
  const folder: TreeNode = { id: "900010", name: "Ro-mini", kind: "folder", depth: 0, childCount: 2 };
  const list: TreeNode = { id: "900011", name: "Set", kind: "playlist", depth: 1, childCount: 1 };
  const openMenu = (kind: string, name: string) => {
    const target = [...host.querySelectorAll(`[data-kind='${kind}']`)].find((element) => element.textContent?.includes(name));
    act(() => { target?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 8, clientY: 8 })); });
  };
  const row = (label: string) => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')]
    .find((item) => item.textContent?.includes(label));

  it("tags and untags the tracks of a folder, and makes the newest list under it", () => {
    const tagged = vi.fn();
    const made = vi.fn();
    act(() => root.render(<TreeView nodes={[folder, list]} selectedId={folder.id} onSelect={() => {}}
      onTagTracks={tagged} onCreateNewestPlaylist={made} />));
    openMenu("folder", "Ro-mini");
    act(() => row("Add My Tag to All Tracks")?.click());
    expect(tagged).toHaveBeenLastCalledWith(folder, true);
    openMenu("folder", "Ro-mini");
    act(() => row("Remove My Tag from All Tracks")?.click());
    expect(tagged).toHaveBeenLastCalledWith(folder, false);
    openMenu("folder", "Ro-mini");
    act(() => row("Create Newest Tracks Playlist")?.click());
    expect(made).toHaveBeenCalledWith(folder);
  });

  it("offers the same over a playlist, and leaves rekordbox's menu alone where nothing takes them", () => {
    const tagged = vi.fn();
    act(() => root.render(<TreeView nodes={[folder, list]} selectedId={list.id} onSelect={() => {}} onTagTracks={tagged} />));
    openMenu("playlist", "Set");
    act(() => row("Add My Tag to All Tracks")?.click());
    expect(tagged).toHaveBeenCalledWith(list, true);

    act(() => root.render(<TreeView nodes={[folder, list]} selectedId={list.id} onSelect={() => {}} />));
    openMenu("playlist", "Set");
    expect(row("Add To Shortcut")).toBeDefined();
    expect(row("Add My Tag to All Tracks")).toBeUndefined();
    expect(row("Create Newest Tracks Playlist")).toBeUndefined();
  });

  it("offers none of them while the library is read-only", () => {
    act(() => root.render(<TreeView nodes={[folder, list]} selectedId={list.id} onSelect={() => {}} readOnly
      onTagTracks={() => {}} onCreateNewestPlaylist={() => {}} />));
    openMenu("playlist", "Set");
    expect(row("Add My Tag to All Tracks")).toBeUndefined();
    expect(row("Create Newest Tracks Playlist")).toBeUndefined();
  });
});

describe("TreeView Order by", () => {
  const heading: TreeNode = { id: "playlists", name: "Playlists", kind: "collection", depth: 0, expanded: true };
  const folder: TreeNode = { id: "900010", name: "Fresh", kind: "folder", depth: 1, childCount: 2 };
  const list: TreeNode = { id: "900011", name: "Set", kind: "playlist", depth: 2, childCount: 1 };
  const nodes = [heading, folder, list];
  const openMenu = (kind: string, name: string) => {
    const target = [...host.querySelectorAll(`[data-kind='${kind}']`)].find((element) => element.textContent?.includes(name));
    act(() => { target?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 8, clientY: 8 })); });
  };
  const row = (label: string) => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')]
    .find((item) => item.textContent?.includes(label));
  /** The submenu's rows, each with whether it is ticked. */
  const choices = () => [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')]
    .map((item) => [item.textContent ?? "", item.getAttribute("aria-checked") === "true"] as const);
  const choose = (label: string) => act(() => [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')]
    .find((item) => item.textContent === label)?.click());

  it("puts a folder in an order from its menu, and says which one is chosen", () => {
    const ordered = vi.fn();
    act(() => root.render(<TreeView nodes={nodes} selectedId={folder.id} onSelect={() => {}}
      onOrderItems={ordered} folderOrders={{ "900010": "-created" }} />));
    openMenu("folder", "Fresh");
    act(() => row("Order by")?.click());
    expect(choices()).toEqual([
      ["Name (A to Z)", false],
      ["Name (Z to A)", false],
      ["Date created (oldest first)", false],
      ["Date created (newest first)", true],
      ["Manual (keep no order)", false],
    ]);
    choose("Name (A to Z)");
    expect(ordered).toHaveBeenLastCalledWith(folder, "name", false);

    openMenu("folder", "Fresh");
    act(() => row("Order by")?.click());
    choose("Date created (oldest first)");
    expect(ordered).toHaveBeenLastCalledWith(folder, "created", false);
    openMenu("folder", "Fresh");
    act(() => row("Order by")?.click());
    choose("Manual (keep no order)");
    expect(ordered).toHaveBeenLastCalledWith(folder, "manual", false);
    expect(ordered).toHaveBeenCalledTimes(3);
  });

  it("ticks Manual for a folder that is kept in no order, and reads another folder's order for another folder", () => {
    act(() => root.render(<TreeView nodes={nodes} selectedId={folder.id} onSelect={() => {}}
      onOrderItems={() => {}} folderOrders={{ "999": "name" }} />));
    openMenu("folder", "Fresh");
    act(() => row("Order by")?.click());
    expect(choices().filter(([, ticked]) => ticked)).toEqual([["Manual (keep no order)", true]]);
  });

  it("reads the Playlists heading's order under the top of the tree, and hands the heading itself to the handler", () => {
    const ordered = vi.fn();
    act(() => root.render(<TreeView nodes={nodes} selectedId={heading.id} onSelect={() => {}}
      onOrderItems={ordered} folderOrders={{ [TREE_ROOT]: "-name" }} />));
    openMenu("collection", "Playlists");
    act(() => row("Order by")?.click());
    expect(choices().filter(([, ticked]) => ticked)).toEqual([["Name (Z to A)", true]]);
    choose("Date created (newest first)");
    expect(ordered).toHaveBeenCalledWith(heading, "-created", false);
  });

  it("leaves the menu as it was where nothing takes the choice, and over a playlist", () => {
    act(() => root.render(<TreeView nodes={nodes} selectedId={folder.id} onSelect={() => {}} />));
    openMenu("folder", "Fresh");
    expect(row("Order by")).toBeUndefined();
    expect(row("Sort Items")).toBeDefined();
    act(() => root.render(<TreeView nodes={nodes} selectedId={list.id} onSelect={() => {}} onOrderItems={() => {}} />));
    openMenu("playlist", "Set");
    expect(row("Order by")).toBeUndefined();
  });

  it("greys Order by while the library is read-only", () => {
    act(() => root.render(<TreeView nodes={nodes} selectedId={folder.id} onSelect={() => {}} readOnly
      onOrderItems={() => {}} folderOrders={{}} />));
    openMenu("folder", "Fresh");
    expect(row("Order by")?.hasAttribute("disabled")).toBe(true);
  });
});
