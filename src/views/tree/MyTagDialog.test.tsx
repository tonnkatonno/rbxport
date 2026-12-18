/**
 * @vitest-environment jsdom
 *
 * The tag dialog of the tree menu: which tag a typed name comes to, and what
 * reaches `onChoose`. The matching itself is `tagChoice`'s, in
 * `src/lib/myTags.test.ts`.
 */
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { MyTagDialog, type MyTagDialogProps } from "./MyTagDialog";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

let host: HTMLDivElement;
let root: Root;
let onChoose: ReturnType<typeof vi.fn>;
let onCancel: ReturnType<typeof vi.fn>;

const CATEGORIES = [
  { id: "1", name: "Genre", tags: [{ id: "10", name: "Acid House" }, { id: "11", name: "minimal" }] },
  { id: "2", name: "Situation", tags: [{ id: "20", name: "Acid House" }] },
];

beforeEach(() => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  onChoose = vi.fn();
  onCancel = vi.fn();
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function open(overrides: Partial<MyTagDialogProps> = {}) {
  act(() => {
    root.render(
      <MyTagDialog add folder target="Ro-mini" categories={CATEGORIES} onChoose={onChoose} onCancel={onCancel} {...overrides} />,
    );
  });
}

const field = () => host.querySelector<HTMLInputElement>('[aria-label="My Tag"]')!;
const category = () => host.querySelector<HTMLSelectElement>('[aria-label="Category"]');
const ok = () => host.querySelector<HTMLButtonElement>("button[type='submit']")!;
const hint = () => host.querySelector("[role='status']")?.textContent;

/** Types into a field the way a user does (see SmartPlaylistEditor.test.tsx). */
function set(el: HTMLInputElement | HTMLSelectElement, value: string) {
  const proto = el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(el, value);
  act(() => {
    el.dispatchEvent(new Event(el instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  });
}

const submit = () => act(() => { ok().click(); });

describe("the My Tag dialog", () => {
  it("names what it does to which tracks", () => {
    open();
    expect(host.querySelector("[role='dialog']")?.getAttribute("aria-label")).toBe("Add My Tag to All Tracks");
    expect(host.textContent).toContain("Every track in the folder Ro-mini and the playlists below it gets the tag.");
    open({ add: false, folder: false, target: "Warm up" });
    expect(host.querySelector("[role='dialog']")?.getAttribute("aria-label")).toBe("Remove My Tag from All Tracks");
    expect(host.textContent).toContain("Every track in the playlist Warm up loses the tag.");
  });

  it("offers nothing until a name is typed, then takes a tag that is there, without case", () => {
    open();
    expect(ok().disabled).toBe(true);
    expect(category()).toBeNull();
    set(field(), " Minimal ");
    expect(ok().disabled).toBe(false);
    expect(hint()).toBe("This tag is in Genre.");
    expect(category()).toBeNull();
    submit();
    expect(onChoose).toHaveBeenCalledWith({ kind: "existing", id: "11" });
  });

  it("makes a tag nobody has in the category chosen", () => {
    open();
    set(field(), "neuro");
    expect(hint()).toBe("A new tag is made in the category below.");
    expect([...category()!.options].map((o) => o.textContent)).toEqual(["Genre", "Situation"]);
    set(category()!, "2");
    submit();
    expect(onChoose).toHaveBeenCalledWith({ kind: "new", category: "2", name: "neuro" });
  });

  it("asks which category when the name is in two", () => {
    open();
    set(field(), "acid house");
    expect(hint()).toBe("Tags with this name are in more than one category. Choose one.");
    set(category()!, "2");
    submit();
    expect(onChoose).toHaveBeenCalledWith({ kind: "existing", id: "20" });
  });

  it("takes a tag off only by the name of one that is there", () => {
    open({ add: false });
    set(field(), "neuro");
    expect(hint()).toBe("No tag has this name.");
    expect(ok().disabled).toBe(true);
    expect(category()).toBeNull();
    set(field(), "minimal");
    expect(ok().disabled).toBe(false);
    submit();
    expect(onChoose).toHaveBeenCalledWith({ kind: "existing", id: "11" });
  });

  it("cancels from Escape, the button and a click outside, and never from a click inside", () => {
    open();
    act(() => { window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); });
    expect(onCancel).toHaveBeenCalledTimes(1);
    act(() => { [...host.querySelectorAll("button")].find((b) => b.textContent === "Cancel")!.click(); });
    expect(onCancel).toHaveBeenCalledTimes(2);
    act(() => { host.querySelector("[role='dialog']")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })); });
    expect(onCancel).toHaveBeenCalledTimes(2);
    act(() => { host.firstElementChild!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })); });
    expect(onCancel).toHaveBeenCalledTimes(3);
    expect(onChoose).not.toHaveBeenCalled();
  });
});
