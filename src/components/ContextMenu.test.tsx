/** @vitest-environment jsdom */
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { MenuContext, MenuRow } from "@/lib/contextMenus";
import { ContextMenu } from "./ContextMenu";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

type Action = "calculate" | "pick:7" | "pick:8" | "again";

const CONTEXT: MenuContext = { inPlaylist: false, hasFile: true, readOnly: false };
const onChoose = vi.fn();
const onClose = vi.fn();
let host: HTMLDivElement;
let root: Root;

function show(rows: readonly MenuRow<Action>[]) {
  act(() => root.render(<ContextMenu<Action> x={10} y={10} rows={rows} context={CONTEXT} label="Track" onChoose={onChoose} onClose={onClose} />));
}
const button = (label: string): HTMLButtonElement => {
  const found = [...document.body.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes(label));
  if (!found) throw new Error(`no button with "${label}"`);
  return found;
};
const click = (label: string) => act(() => button(label).click());

beforeEach(() => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  onChoose.mockReset();
  onClose.mockReset();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const calculate = (items: readonly MenuRow<Action>[]): MenuRow<Action> => ({
  label: "Calculate", action: "calculate", submenu: true, items,
});

describe("an entry with an action of its own and a submenu", () => {
  it("runs the action on the click and keeps the menu open with its submenu showing", () => {
    show([calculate([{ label: "Click to calculate", action: null }])]);
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')).toBeNull();

    click("Calculate");
    expect(onChoose).toHaveBeenCalledExactlyOnceWith("calculate");
    expect(onClose).not.toHaveBeenCalled();
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')).not.toBeNull();

    // A second click does not close it again: the work is already under way.
    click("Calculate");
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')).not.toBeNull();
  });

  it("is a button that can be pressed, though everything under it is greyed", () => {
    show([calculate([{ label: "Click to calculate", action: null }])]);
    expect(button("Calculate").disabled).toBe(false);
  });

  it("still opens and closes a plain submenu with the click, as it did", () => {
    show([{ label: "Load", action: null, submenu: true, items: [{ label: "Load track to player 1", action: "again" }] }]);
    click("Load");
    expect(document.body.querySelector('[role="menu"][aria-label="Load"]')).not.toBeNull();
    expect(onChoose).not.toHaveBeenCalled();
    click("Load");
    expect(document.body.querySelector('[role="menu"][aria-label="Load"]')).toBeNull();
  });
});

describe("the rows of such a submenu", () => {
  it("draws a row that stands for work as busy", () => {
    show([calculate([{ label: "Calculating…", action: null, busy: true }])]);
    click("Calculate");
    const busy = button("Calculating");
    expect(busy.getAttribute("aria-busy")).toBe("true");
    expect(busy.disabled).toBe(true);
  });

  it("shows a figure at the end of a row and the hover text, and marks the list as one", () => {
    show([calculate([
      { label: "Artist – Title", action: "pick:7", detail: "87%", tip: "Artist – Title\n5A · 174.00 BPM", keepOpen: true },
    ])]);
    click("Calculate");
    const row = button("Artist");
    expect(row.textContent).toContain("87%");
    expect(row.title).toBe("Artist – Title\n5A · 174.00 BPM");
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')?.hasAttribute("data-list")).toBe(true);
  });

  it("draws the figures of a row as columns before the one at its end, and marks a list with only figures as one", () => {
    show([calculate([
      { label: "Best by ear %", action: null, figures: ["Score"], detail: "Ear \u25be" },
      { label: "Artist \u2013 Title", action: "pick:7", figures: ["63%"], detail: "87%", keepOpen: true },
    ])]);
    click("Calculate");
    const cells = [...button("Artist").querySelectorAll("span")].map((span) => span.textContent);
    expect(cells).toEqual(["Artist \u2013 Title", "63%", "87%"]);
    expect(button("Best by ear").disabled).toBe(true);
    expect([...button("Best by ear").querySelectorAll("span")].map((span) => span.textContent)).toEqual(["Best by ear %", "Score", "Ear \u25be"]);
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')?.hasAttribute("data-list")).toBe(true);
    // Only figures, no detail: still a list of figures.
    show([calculate([{ label: "Only", action: "pick:7", figures: ["5%"] }])]);
    click("Calculate");
    expect(document.body.querySelector('[role="menu"][aria-label="Calculate"]')?.hasAttribute("data-list")).toBe(true);
  });

  it("stays open after a row that asks for the next step, and closes after one that finishes", () => {
    show([calculate([
      { label: "First", action: "pick:7", detail: "90%", keepOpen: true },
      { label: "Second", action: "pick:8", detail: "80%" },
    ])]);
    click("Calculate");
    click("First");
    expect(onChoose).toHaveBeenLastCalledWith("pick:7");
    expect(onClose).not.toHaveBeenCalled();
    click("Second");
    expect(onChoose).toHaveBeenLastCalledWith("pick:8");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("holds two rows named alike, as a list of tracks can", () => {
    const warn = vi.spyOn(console, "error").mockImplementation(() => undefined);
    show([calculate([
      { label: "Same – Name", action: "pick:7", detail: "90%", keepOpen: true },
      { label: "Same – Name", action: "pick:8", detail: "80%", keepOpen: true },
    ])]);
    click("Calculate");
    expect(document.body.querySelectorAll('[role="menuitem"]').length).toBe(3);
    // React says so on the console when two siblings share a key.
    expect(warn).not.toHaveBeenCalled();
    warn.mockRestore();
  });
});
