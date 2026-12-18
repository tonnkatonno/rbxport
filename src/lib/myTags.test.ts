import { describe, expect, it } from "vitest";
import { MY_TAG_LIMIT, findTags, newMyTagName, roomyCategories, tagChoice } from "./myTags";

describe("newMyTagName", () => {
  it("names a new tag as rekordbox's createNewItemName does", () => {
    expect(newMyTagName([])).toBe("My Comment");
    expect(newMyTagName(["Peak"])).toBe("My Comment");
    expect(newMyTagName(["My Comment"])).toBe("My Comment (1)");
    expect(newMyTagName(["My Comment (1)", "My Comment"])).toBe("My Comment (2)");
    expect(newMyTagName(["My Comment", "My Comment (2)"])).toBe("My Comment (1)");
    expect(newMyTagName(["my comment"])).toBe("My Comment");
  });

  it("caps a category at rekordbox's fifty", () => {
    expect(MY_TAG_LIMIT).toBe(50);
  });
});

describe("finding the tag a name means", () => {
  const categories = [
    { id: "1", name: "Genre", tags: [{ id: "10", name: "Acid House" }, { id: "11", name: "minimal" }] },
    { id: "2", name: "Situation", tags: [{ id: "20", name: "Acid House" }] },
    { id: "3", name: "Full", tags: Array.from({ length: MY_TAG_LIMIT }, (_, i) => ({ id: `3${i}`, name: `t${i}` })) },
  ];

  it("matches without case or the spaces around the name, in every category that has it", () => {
    expect(findTags(categories, "  MINIMAL ").map((t) => t.id)).toEqual(["11"]);
    expect(findTags(categories, "acid house").map((t) => [t.id, t.categoryName])).toEqual([["10", "Genre"], ["20", "Situation"]]);
    expect(findTags(categories, "")).toEqual([]);
    expect(findTags(categories, "neuro")).toEqual([]);
  });

  it("is the one tag of that name, or the one in the chosen category", () => {
    expect(tagChoice(categories, "Minimal", "2", true)).toEqual({ kind: "existing", id: "11" });
    expect(tagChoice(categories, "Acid House", "2", false)).toEqual({ kind: "existing", id: "20" });
    expect(tagChoice(categories, "Acid House", "1", false)).toEqual({ kind: "existing", id: "10" });
    // The chosen category has none of that name: the first that does.
    expect(tagChoice(categories, "Acid House", "3", false)).toEqual({ kind: "existing", id: "10" });
  });

  it("is a new tag in the chosen category for a name nobody has, when adding", () => {
    expect(tagChoice(categories, " neuro ", "1", true)).toEqual({ kind: "new", category: "1", name: "neuro" });
    expect(tagChoice(categories, "neuro", "1", false)).toBeNull();
    expect(tagChoice(categories, "   ", "1", true)).toBeNull();
    // A category that is full, or not there, takes nothing.
    expect(tagChoice(categories, "neuro", "3", true)).toBeNull();
    expect(tagChoice(categories, "neuro", "9", true)).toBeNull();
    expect(roomyCategories(categories).map((c) => c.id)).toEqual(["1", "2"]);
  });
});
