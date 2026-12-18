/**
 * rekordbox's My Tag rules that the window needs as well as the backend,
 * and how a tag typed in a dialog is found among the library's.
 *
 * The backend's writer (`rbl_db::write`) keeps the same two rules, from the
 * same static analysis of rekordbox 7.2.19 for macOS (arm64).
 */
import type { TagChoice } from "@/ipc/types";

/**
 * The most tags one category holds. rekordbox greys a category's `+` at
 * this many: `BrowseMyTagView`'s constructor stores 50, and
 * `MyTagItemComponent::isActiveButton` @0x10066c940 compares the
 * category's tag count with it.
 */
export const MY_TAG_LIMIT = 50;

/**
 * The name Adding My Tag gives a new tag: "My Comment", or "My Comment (n)"
 * with the smallest n from 1 that no tag in the category already has,
 * compared exactly (`BrowseMyTagView::createNewItemName` @0x10066e770).
 */
export function newMyTagName(existing: readonly string[]): string {
  const base = "My Comment";
  let name = base;
  for (let n = 1; existing.includes(name); n += 1) name = `${base} (${n})`;
  return name;
}

type Categories = readonly { id: string; name: string; tags: readonly { id: string; name: string }[] }[];

/** A tag found by name, with the category it is in. */
export interface FoundTag {
  id: string;
  name: string;
  category: string;
  categoryName: string;
}

/**
 * The tags called `name`, compared without case or the spaces around it. A
 * name can be in several categories ("Acid House" is in two of the reference
 * library's), so this is a list.
 */
export function findTags(categories: Categories, name: string): FoundTag[] {
  const wanted = name.trim().toLowerCase();
  if (wanted === "") return [];
  return categories.flatMap((category) =>
    category.tags
      .filter((tag) => tag.name.trim().toLowerCase() === wanted)
      .map((tag) => ({ id: tag.id, name: tag.name, category: category.id, categoryName: category.name })),
  );
}

/** The categories that can take one more tag. */
export function roomyCategories(categories: Categories): Categories {
  return categories.filter((category) => category.tags.length < MY_TAG_LIMIT);
}

/**
 * Which tag a name typed in the tag dialog means, for `tagNodeTracks`:
 *
 * - A name that is one tag's is that tag.
 * - One that is in several categories is the one in `category`, or the first
 *   if `category` has none of that name.
 * - One that is nobody's is a new tag at the end of `category` when tags are
 *   being put on (`add`), and nothing when they are being taken off, or when
 *   `category` is full or not there.
 */
export function tagChoice(
  categories: Categories,
  name: string,
  category: string,
  add: boolean,
): TagChoice | null {
  const found = findTags(categories, name);
  const chosen = found.find((tag) => tag.category === category) ?? found[0];
  if (chosen) return { kind: "existing", id: chosen.id };
  if (!add || name.trim() === "") return null;
  return roomyCategories(categories).some((c) => c.id === category)
    ? { kind: "new", category, name: name.trim() }
    : null;
}
