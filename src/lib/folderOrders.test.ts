import { describe, expect, it } from "vitest";

import { keptInNoOrder, keptInOrder, ordersOfFoldersThere, type FolderOrders } from "./folderOrders";

const tree = [
  { id: "all", kind: "allTracks" as const },
  { id: "playlists", kind: "collection" as const },
  { id: "10", kind: "folder" as const },
  { id: "11", kind: "playlist" as const },
  { id: "12", kind: "folder" as const },
  { id: "13", kind: "smartPlaylist" as const },
];

describe("keptInOrder", () => {
  it("puts a folder in an order without touching the others, or the object it was given", () => {
    const before: FolderOrders = { "10": "name" };
    const after = keptInOrder(before, "12", "-created");
    expect(after).toEqual({ "10": "name", "12": "-created" });
    expect(before).toEqual({ "10": "name" });
  });

  it("changes the order of a folder that was kept in one already", () => {
    expect(keptInOrder({ "10": "name", root: "created" }, "10", "-name")).toEqual({ "10": "-name", root: "created" });
  });

  it("is happy with a folder id that is a name Object has of its own", () => {
    const after = keptInOrder({}, "__proto__", "name");
    expect(Object.keys(after)).toEqual(["__proto__"]);
    expect(Object.getPrototypeOf(after)).toBe(Object.prototype);
  });
});

describe("keptInNoOrder", () => {
  it("takes one folder out and keeps the rest", () => {
    expect(keptInNoOrder({ "10": "name", "12": "-created", root: "created" }, "12")).toEqual({ "10": "name", root: "created" });
  });

  it("leaves the orders as they are for a folder that was not in one", () => {
    expect(keptInNoOrder({ "10": "name" }, "99")).toEqual({ "10": "name" });
    expect(keptInNoOrder({}, "root")).toEqual({});
  });

  it("does not touch the object it was given", () => {
    const before: FolderOrders = { "10": "name" };
    keptInNoOrder(before, "10");
    expect(before).toEqual({ "10": "name" });
  });
});

describe("ordersOfFoldersThere", () => {
  it("is the same object when every mark still names a folder, so nothing is stored", () => {
    const orders: FolderOrders = { "10": "name", "12": "-created", root: "created" };
    expect(ordersOfFoldersThere(orders, tree)).toBe(orders);
    const none: FolderOrders = {};
    expect(ordersOfFoldersThere(none, tree)).toBe(none);
  });

  it("drops a mark whose folder is gone, and keeps the Playlists heading, which is always there", () => {
    expect(ordersOfFoldersThere({ "10": "name", "99": "-name", root: "created" }, tree)).toEqual({ "10": "name", root: "created" });
    expect(ordersOfFoldersThere({ root: "created" }, [])).toEqual({ root: "created" });
  });

  it("drops a mark that names something that is not a folder", () => {
    // A playlist, an intelligent playlist, a node of another kind: a mark on them can only be left from another library.
    expect(ordersOfFoldersThere({ "11": "name", "13": "name", all: "name", playlists: "name", "10": "name" }, tree)).toEqual({ "10": "name" });
  });

  it("drops every mark in a library that has none of the folders", () => {
    expect(ordersOfFoldersThere({ "10": "name", "12": "created" }, [{ id: "playlists", kind: "collection" }])).toEqual({});
  });
});
