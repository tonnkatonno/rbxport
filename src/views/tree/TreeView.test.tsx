/** @vitest-environment jsdom */
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { TreeNode } from "@/ipc/types";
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
