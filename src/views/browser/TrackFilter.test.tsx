/** @vitest-environment jsdom */
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { TrackLookups } from "@/ipc/types";
import { EMPTY_FILTER, toSpecFilter, type FilterState } from "@/lib/trackFilter";
import { TrackFilter } from "./TrackFilter";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

let host: HTMLDivElement;
let root: Root;
let latest: FilterState;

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

const CATEGORIES: TrackLookups["myTagCategories"] = [
  { id: "1", name: "Genre", tags: [{ id: "10", name: "minimal" }, { id: "11", name: "neuro" }] },
  { id: "2", name: "Situation", tags: [{ id: "20", name: "warm" }] },
];

/** The bar over its own state, as the app holds it. */
function Bar() {
  const [state, setState] = useState<FilterState>(EMPTY_FILTER);
  latest = state;
  return <TrackFilter state={state} onChange={setState} values={null} masterBpmX100={null} myTags={CATEGORIES} />;
}

const mount = () => act(() => root.render(<Bar />));
const columns = () => [...host.querySelectorAll<HTMLElement>("[data-testid='filter-tag-column']")];
const chip = (name: string) => {
  const found = [...host.querySelectorAll<HTMLElement>("[role='option']")].find((c) => c.textContent?.replace(/^!/, "") === name);
  if (!found) throw new Error(`no chip ${name}`);
  return found;
};
const click = (element: Element) => act(() => (element as HTMLElement).click());
const button = (column: HTMLElement, text: string) =>
  [...column.querySelectorAll("button")].find((b) => b.textContent === text) as HTMLButtonElement;

describe("the My Tag columns of the Track Filter", () => {
  it("draws a column for each category, with its tags as chips, and pads to four", () => {
    mount();
    expect(columns()).toHaveLength(4);
    expect(columns().slice(0, 2).map((c) => c.querySelector("[class*='label']")?.textContent)).toEqual(["Genre", "Situation"]);
    expect([...columns()[0]!.querySelectorAll("[role='option']")].map((c) => c.textContent)).toEqual(["minimal", "neuro"]);
  });

  it("a chip is clicked through the tag, !tag and off, and ticks its column", () => {
    mount();
    expect(latest.tags[0]?.enabled).toBe(false);
    click(chip("minimal"));
    expect(latest.tags[0]).toEqual({ enabled: true, any: false, picks: [{ id: "10", not: false }] });
    expect(chip("minimal").getAttribute("data-state")).toBe("has");
    expect(columns()[0]?.querySelector("button[role='checkbox']")?.getAttribute("aria-checked")).toBe("true");

    click(chip("minimal"));
    expect(latest.tags[0]?.picks).toEqual([{ id: "10", not: true }]);
    expect(chip("minimal").textContent).toBe("!minimal");
    expect(chip("minimal").getAttribute("aria-label")).toBe("not minimal");
    expect(chip("minimal").getAttribute("data-state")).toBe("not");

    click(chip("minimal"));
    expect(latest.tags[0]?.picks).toEqual([]);
    expect(chip("minimal").getAttribute("data-state")).toBe("off");
  });

  it("asks the backend for the tracks that are not minimal", () => {
    mount();
    click(chip("minimal"));
    click(chip("minimal"));
    expect(toSpecFilter(latest, null)).toEqual({ tags: [{ any: false, picks: [{ id: "10", not: true }] }] });
  });

  it("the AND / OR of a column is its own", () => {
    mount();
    const [genre, situation] = columns() as [HTMLElement, HTMLElement];
    click(button(genre, "OR"));
    expect(latest.tags.map((c) => c.any)).toEqual([true, false, false, false]);
    expect(button(genre, "OR").getAttribute("aria-pressed")).toBe("true");
    expect(button(genre, "AND").getAttribute("aria-pressed")).toBe("false");
    expect(button(situation, "AND").getAttribute("aria-pressed")).toBe("true");
    click(chip("minimal"));
    click(chip("neuro"));
    click(chip("neuro"));
    expect(toSpecFilter(latest, null)).toEqual({
      tags: [{ any: true, picks: [{ id: "10", not: false }, { id: "11", not: true }] }],
    });
  });

  it("unticking a column keeps its picks, and RST clears them", () => {
    mount();
    click(chip("warm"));
    const box = columns()[1]?.querySelector("button[role='checkbox']") as HTMLElement;
    click(box);
    expect(latest.tags[1]).toEqual({ enabled: false, any: false, picks: [{ id: "20", not: false }] });
    expect(toSpecFilter(latest, null)).toBeUndefined();
    click(box);
    expect(toSpecFilter(latest, null)).toEqual({ tags: [{ any: false, picks: [{ id: "20", not: false }] }] });
    click(host.querySelector("button[aria-label='Reset']")!);
    expect(latest).toEqual(EMPTY_FILTER);
  });
});
