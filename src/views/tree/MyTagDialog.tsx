/**
 * Add My Tag to All Tracks, and Remove My Tag from All Tracks: the dialog
 * the tree menu opens over a playlist, an intelligent playlist or a folder.
 *
 * Which tag is a name typed, as in the My Tag panel's own `+`, but with the
 * library's tags to hand: a name that is a tag's is that tag, and a name that
 * nobody has is a new tag when tags are being put on, made at the end of the
 * category chosen below. A name in several categories ("Acid House" is in two
 * of the reference library's) asks which. `tagChoice` in `@/lib/myTags`
 * decides; this only draws what it decided.
 */
import { useEffect, useId, useMemo, useRef, useState } from "react";

import type { TagChoice, TrackLookups } from "@/ipc/types";
import { findTags, roomyCategories, tagChoice } from "@/lib/myTags";
import styles from "./MyTagDialog.module.css";

export interface MyTagDialogProps {
  /** Putting the tag on, or taking it off. */
  add: boolean;
  /** The playlist or folder, by name. */
  target: string;
  /** What kind of node it is: a folder's tracks are those of everything below it. */
  folder: boolean;
  /** The library's My Tags by category. */
  categories: TrackLookups["myTagCategories"];
  onChoose: (tag: TagChoice) => void;
  onCancel: () => void;
}

export function MyTagDialog({ add, target, folder, categories, onChoose, onCancel }: MyTagDialogProps) {
  const [name, setName] = useState("");
  const [category, setCategory] = useState(() => roomyCategories(categories)[0]?.id ?? categories[0]?.id ?? "");
  const field = useRef<HTMLInputElement>(null);
  const names = useId();
  const cancel = useRef(onCancel);
  useEffect(() => {
    cancel.current = onCancel;
  }, [onCancel]);
  useEffect(() => field.current?.focus(), []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") cancel.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const found = useMemo(() => findTags(categories, name), [categories, name]);
  const title = add ? "Add My Tag to All Tracks" : "Remove My Tag from All Tracks";
  // Which categories the name can go with: the ones that hold it, or for a
  // new tag the ones with room. The category in force is the one the list
  // shows, which is the first when the one chosen before is not in it.
  const options = found.length > 1
    ? found.map((tag) => ({ id: tag.category, name: tag.categoryName }))
    : found.length === 0 && add && name.trim() !== ""
      ? roomyCategories(categories).map((c) => ({ id: c.id, name: c.name }))
      : [];
  const inForce = options.some((o) => o.id === category) ? category : (options[0]?.id ?? category);
  const choice = tagChoice(categories, name, inForce, add);
  const hint = name.trim() === ""
    ? ""
    : found.length === 1
      ? `This tag is in ${found[0]?.categoryName ?? ""}.`
      : found.length > 1
        ? "Tags with this name are in more than one category. Choose one."
        : add
          ? options.length > 0
            ? "A new tag is made in the category below."
            : "Every category is full."
          : "No tag has this name.";
  const unique = [...new Set(categories.flatMap((c) => c.tags.map((tag) => tag.name)))];

  return (
    <div className={styles.backdrop} onMouseDown={onCancel} role="presentation">
      <div
        className={styles.window}
        onMouseDown={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <header className={styles.titlebar}>{title}</header>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (choice) onChoose(choice);
          }}
        >
          <div className={styles.body}>
            <div className={styles.what}>
              Every track in the {folder ? "folder" : "playlist"} <b>{target}</b>
              {folder ? " and the playlists below it" : ""} {add ? "gets the tag." : "loses the tag."}
            </div>
            <label className={styles.row}>
              <span>My Tag</span>
              <input
                ref={field}
                className={styles.input}
                value={name}
                list={names}
                autoComplete="off"
                onChange={(e) => setName(e.target.value)}
                aria-label="My Tag"
              />
              <datalist id={names}>
                {unique.map((tag) => (
                  <option key={tag} value={tag} />
                ))}
              </datalist>
            </label>
            {options.length > 0 ? (
              <label className={styles.row}>
                <span>Category</span>
                <select
                  className={styles.select}
                  aria-label="Category"
                  value={inForce}
                  onChange={(e) => setCategory(e.target.value)}
                >
                  {options.map((o) => (
                    // Category names repeat ("Empty Category"), so the id keys them.
                    <option key={o.id} value={o.id}>{o.name}</option>
                  ))}
                </select>
              </label>
            ) : null}
            <div className={styles.hint} role="status">{hint}</div>
          </div>
          <footer className={styles.footer}>
            <button type="submit" className={styles.button} disabled={!choice}>
              {add ? "Add" : "Remove"}
            </button>
            <button type="button" className={styles.button} onClick={onCancel}>
              Cancel
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}
