/** @vitest-environment jsdom */
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { DoublePartner, DoublePartners, RowDto } from "@/ipc/types";

const doublePartners = vi.fn<(trackId: string, limit?: number, second?: boolean) => Promise<DoublePartners>>();
const transitionPartners = vi.fn<(trackId: string, limit?: number) => Promise<DoublePartners>>();
vi.mock("@/ipc/client", () => ({ getBackend: () => Promise.resolve({ doublePartners, transitionPartners }) }));

import { useDoublePartners, type DoubleDeps, type DoubleState } from "./useDoublePartners";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

let host: HTMLDivElement;
let root: Root;
let latest: DoubleState;

const row = (id: string, title: string, artist: string): RowDto => ({
  id, trackNo: 1, title, artist, album: "", genre: "", label: "", comment: "", bpmX100: 17_400, key: "5A", durationSec: 200,
  rating: 0, analysed: 1, dateAdded: "", releaseDate: "", hotCues: [], artworkHue: 0, hasArtwork: false,
});
const partner = (id: string, fit: number | null): DoublePartner => ({
  row: row(id, `Title ${id}`, `Artist ${id}`), fit, score: 91.2, pairScore: null, keyDistance: 1, bpmDiffPct: 0.57,
});
const answer = (over: Partial<DoublePartners> = {}): DoublePartners => ({
  seed: "10", partners: [partner("20", 87.4), partner("30", null)], issue: null, proPending: false, missing: 0, narrowing: null, scoring: null, ...over,
});

function Probe(props: DoubleDeps) {
  latest = useDoublePartners(props);
  return null;
}

const onLoadDeck = vi.fn();
const onLoadLink = vi.fn();
const deps = (over: Partial<DoubleDeps> = {}): DoubleDeps => ({
  decks: 2, links: [{ number: 1, name: "CDJ-2000NXS2" }, { number: 3, name: "CDJ-2000NXS2" }], onLoadDeck, onLoadLink, ...over,
});
function render(props: DoubleDeps) {
  act(() => root.render(<Probe {...props} />));
}
/** Lets a promise the hook is waiting on settle. */
async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  doublePartners.mockReset();
  transitionPartners.mockReset();
  onLoadDeck.mockReset();
  onLoadLink.mockReset();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("the second of two lists of doubles", () => {
  it("asks the searcher for the list picked the other way, and the first list as it always did", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps({ kind: "double2", count: 25 }));
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenCalledTimes(1);
    expect(doublePartners).toHaveBeenCalledWith("10", 25, true);
    expect(transitionPartners).not.toHaveBeenCalled();
    act(() => latest.reset());
    render(deps({ count: 25 }));
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenLastCalledWith("10", 25);
  });

  it("is a list of doubles for its header and its notes, picked by what its entry says", async () => {
    doublePartners.mockResolvedValue(answer({ scoring: { model: true, scored: 2, pending: 3 }, partners: [{ ...partner("20", 87.4), pairScore: 71 }, partner("30", 60)] }));
    render(deps({ kind: "double2", pickedBy: "score", orderedBy: "score" }));
    act(() => latest.start("10"));
    await settle();
    const menu = latest.menu;
    expect(menu.status).toBe("list");
    if (menu.status !== "list") return;
    expect(menu.columns).toEqual({ picked: "Best by score", score: true, sortedBy: "score" });
    expect(menu.note).toBe("3 scores still being worked out: open the list again in a minute");
  });

  it("picks a partner and sends it to a player as the first list does", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps({ kind: "double2" }));
    act(() => latest.start("10"));
    await settle();
    act(() => latest.pick("20"));
    expect(latest.menu.status).toBe("where");
    act(() => latest.load("deck2"));
    expect(onLoadDeck).toHaveBeenCalledWith("b", expect.objectContaining({ id: "20" }));
    act(() => latest.back());
    expect(latest.menu.status).toBe("list");
  });
});

describe("Calculate 10 Best Double Possibilities", () => {
  it("asks the searcher for ten when clicked, spins meanwhile, and then lists them best first", async () => {
    let done: (value: DoublePartners) => void = () => undefined;
    doublePartners.mockReturnValue(new Promise((resolve) => { done = resolve; }));
    render(deps());
    expect(latest.menu).toEqual({ status: "idle" });

    act(() => latest.start("10"));
    expect(latest.menu).toEqual({ status: "loading" });
    await settle();
    expect(doublePartners).toHaveBeenCalledWith("10", 10);

    await act(async () => {
      done(answer());
      await Promise.resolve();
    });
    expect(latest.menu.status).toBe("list");
    if (latest.menu.status !== "list") return;
    expect(latest.menu.partners.map((p) => [p.id, p.fit])).toEqual([["20", 87.4], ["30", null]]);
    expect(latest.menu.partners[0]?.tip).toContain("ear 87%");
    expect(latest.menu.partners[0]?.tip).toContain("key distance 1");
  });

  it("asks once: a click while it works, or over the finished list, asks nothing more", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps());
    act(() => latest.start("10"));
    act(() => latest.start("10"));
    await settle();
    act(() => latest.start("10"));
    expect(doublePartners).toHaveBeenCalledTimes(1);
    expect(latest.menu.status).toBe("list");
  });

  it("asks which player once a partner is picked: the decks drawn and the CDJs on the link", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    act(() => latest.pick("30"));
    expect(latest.menu.status).toBe("where");
    if (latest.menu.status !== "where") return;
    expect(latest.menu.partner.id).toBe("30");
    expect(latest.menu.targets.map((t) => t.token)).toEqual(["deck1", "deck2", "link1", "link3"]);
  });

  it("offers only the decks the layout draws, and nothing when there are none and no CDJ", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps({ decks: 1, links: [] }));
    act(() => latest.start("10"));
    await settle();
    act(() => latest.pick("20"));
    expect(latest.menu.status === "where" && latest.menu.targets.map((t) => t.token)).toEqual(["deck1"]);

    render(deps({ decks: 0, links: [] }));
    expect(latest.menu.status === "where" && latest.menu.targets).toEqual([]);
  });

  it("loads the picked track into the deck or the CDJ that was chosen", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    // Nothing is picked yet: nothing is loaded.
    act(() => latest.load("deck1"));
    expect(onLoadDeck).not.toHaveBeenCalled();

    act(() => latest.pick("30"));
    act(() => latest.load("deck2"));
    expect(onLoadDeck).toHaveBeenCalledWith("b", expect.objectContaining({ id: "30", title: "Title 30" }));
    act(() => latest.load("deck1"));
    expect(onLoadDeck).toHaveBeenLastCalledWith("a", expect.objectContaining({ id: "30" }));
    act(() => latest.load("link3"));
    expect(onLoadLink).toHaveBeenCalledWith(3, "30");
    act(() => latest.load("link"));
    act(() => latest.load("nonsense"));
    expect(onLoadLink).toHaveBeenCalledTimes(1);
    expect(onLoadDeck).toHaveBeenCalledTimes(2);
  });

  it("goes back from the question to the list, and a click on the entry does the same", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    act(() => latest.pick("20"));
    act(() => latest.back());
    expect(latest.menu.status).toBe("list");
    act(() => latest.pick("20"));
    act(() => latest.start("10"));
    expect(latest.menu.status).toBe("list");
    expect(doublePartners).toHaveBeenCalledTimes(1);
  });

  it("says why it failed, and a second click tries again", async () => {
    doublePartners.mockRejectedValueOnce({ kind: "notFound", message: "Double Possibilities is not running: nothing answers at 127.0.0.1:8123." });
    doublePartners.mockResolvedValueOnce(answer());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu).toMatchObject({ status: "failed", message: expect.stringContaining("not running") });
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status).toBe("list");
    expect(doublePartners).toHaveBeenCalledTimes(2);
  });

  it("drops an answer that comes after the menu was closed", async () => {
    let done: (value: DoublePartners) => void = () => undefined;
    doublePartners.mockReturnValue(new Promise((resolve) => { done = resolve; }));
    render(deps());
    act(() => latest.start("10"));
    act(() => latest.reset());
    expect(latest.menu).toEqual({ status: "idle" });
    await act(async () => {
      done(answer());
      await Promise.resolve();
    });
    expect(latest.menu).toEqual({ status: "idle" });
  });

  it("says there is no percentage when the searcher has none for any of them, and gives their key and tempo", async () => {
    doublePartners.mockResolvedValueOnce(answer({ partners: [partner("20", null), partner("30", null)] }));
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status).toBe("list");
    if (latest.menu.status !== "list") return;
    expect(latest.menu.note).toBe("No ear percentage yet: ordered by key, tempo and energy");
    expect(latest.menu.partners.map((p) => p.facts)).toEqual(["5A \u00b7 174", "5A \u00b7 174"]);

    // With a percentage for one of them, nothing needs saying.
    act(() => latest.reset());
    doublePartners.mockResolvedValueOnce(answer());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.note).toBeUndefined();
  });

  it("asks for as many as Preferences say, ten when it is not told", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps({ count: 25 }));
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenLastCalledWith("10", 25);
    // The list length changes while the window is open: the next ask uses it.
    act(() => latest.reset());
    render(deps({ count: 3 }));
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenLastCalledWith("10", 3);
    act(() => latest.reset());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenLastCalledWith("10", 10);
  });

  it("says when the list kept to the searcher's narrowing, in a line of its own above the rest", async () => {
    doublePartners.mockResolvedValueOnce(answer({ narrowing: { playlists: 6, tracks: 3455 }, missing: 2 }));
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.narrowing).toBe("Narrowed to 6 playlists / folders (3,455 tracks)");
    expect(latest.menu.status === "list" && latest.menu.note).toBe("2 more not in this library");

    act(() => latest.reset());
    doublePartners.mockResolvedValueOnce(answer({ narrowing: { playlists: 1, tracks: 1 } }));
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.narrowing).toBe("Narrowed to 1 playlist / folder (1 track)");

    // The whole library in play: nothing to say.
    act(() => latest.reset());
    doublePartners.mockResolvedValueOnce(answer({ narrowing: null }));
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && "narrowing" in latest.menu).toBe(false);
  });

  it("keeps the narrowing line when the narrowing left nothing to offer", async () => {
    doublePartners.mockResolvedValueOnce(
      answer({ partners: [], narrowing: { playlists: 2, tracks: 40 }, issue: "nothing in the narrowing fits" }),
    );
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu).toEqual({
      status: "list",
      partners: [],
      columns: { picked: "Best by ear %", score: false, sortedBy: "ear" },
      narrowing: "Narrowed to 2 playlists / folders (40 tracks)",
      note: "nothing in the narrowing fits",
    });
  });

  it("puts what else the answer says under the list: why there is nothing, what the library lacks", async () => {
    doublePartners.mockResolvedValueOnce(answer({ partners: [], issue: "the seed has no key or BPM" }));
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu).toEqual({
      status: "list",
      partners: [],
      columns: { picked: "Best by ear %", score: false, sortedBy: "ear" },
      note: "the seed has no key or BPM",
    });

    act(() => latest.reset());
    doublePartners.mockResolvedValueOnce(answer({ missing: 2, proPending: true }));
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.note).toBe("2 more not in this library · the order may still improve");
  });
});

describe("the figures of a list of doubles", () => {
  const scored = (over: Partial<DoublePartners> = {}): DoublePartners =>
    answer({
      partners: [{ ...partner("20", 87.4), pairScore: 63.2 }, { ...partner("30", 40), pairScore: null }],
      scoring: { model: true, scored: 1, pending: 0 },
      ...over,
    });
  const columns = (menu: DoubleState["menu"]) => (menu.status === "list" ? menu.columns : undefined);

  it("gives the pair score a column when the searcher worked scores out, and heads the list by what it was picked by", async () => {
    doublePartners.mockResolvedValue(scored());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(columns(latest.menu)).toEqual({ picked: "Best by ear %", score: true, sortedBy: "ear" });
    expect(latest.menu.status === "list" && latest.menu.partners.map((p) => p.pairScore)).toEqual([63.2, null]);
  });

  it("marks the figure the list is ordered by, and none when it is as picked", async () => {
    doublePartners.mockResolvedValue(scored());
    for (const [orderedBy, sortedBy] of [["ear", "ear"], ["score", "score"], ["picked", null]] as const) {
      render(deps({ orderedBy }));
      act(() => latest.reset());
      act(() => latest.start("10"));
      await settle();
      expect(columns(latest.menu)?.sortedBy).toBe(sortedBy);
    }
  });

  it("says what the list was picked by, and that a pick by score without a model was made by the ear", async () => {
    doublePartners.mockResolvedValue(scored());
    for (const [pickedBy, picked] of [["ear", "Best by ear %"], ["score", "Best by score"], ["random", "Random pick"]] as const) {
      render(deps({ pickedBy }));
      act(() => latest.reset());
      act(() => latest.start("10"));
      await settle();
      expect(columns(latest.menu)?.picked).toBe(picked);
    }
    // No trained model: no score to pick by, no column, and an order by the score has no figure to mark.
    doublePartners.mockResolvedValue(scored({ scoring: { model: false, scored: 0, pending: 0 } }));
    render(deps({ pickedBy: "score", orderedBy: "score" }));
    act(() => latest.reset());
    act(() => latest.start("10"));
    await settle();
    expect(columns(latest.menu)).toEqual({ picked: "Best by ear %", score: false, sortedBy: null });
    expect(latest.menu.status === "list" && latest.menu.note).toBe("No pair-score model trained yet, so there is no score");
  });

  it("has no score column where the searcher was not asked for scores, or is too old to send them", async () => {
    doublePartners.mockResolvedValue(answer({ scoring: null }));
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(columns(latest.menu)?.score).toBe(false);
  });

  it("says how many scores are still being worked out, since the searcher finishes them on its own", async () => {
    doublePartners.mockResolvedValue(scored({ scoring: { model: true, scored: 20, pending: 5 } }));
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.note).toBe("5 scores still being worked out: open the list again in a minute");
  });

  it("names the searcher's own closeness figure apart from the score in the hover text", async () => {
    doublePartners.mockResolvedValue(scored());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    const tips = latest.menu.status === "list" ? latest.menu.partners.map((p) => p.tip) : [];
    expect(tips[0]).toContain("ear 87% \u00b7 score 63% \u00b7 closeness 91");
    expect(tips[1]).toContain("ear 40% \u00b7 closeness 91");
    expect(tips[1]).not.toContain("score");
  });
});

describe("Calculate 10 Best Transition Possibilities", () => {
  const transitions = (kind: "transition" | "double" = "transition") => deps({ kind });

  it("asks the searcher for the tracks that follow, and never for doubles", async () => {
    transitionPartners.mockResolvedValue(answer({ partners: [partner("20", null), partner("30", null)] }));
    render(deps({ kind: "transition" }));
    act(() => latest.start("10"));
    expect(latest.menu).toEqual({ status: "loading" });
    await settle();
    expect(transitionPartners).toHaveBeenCalledWith("10", 10);
    expect(doublePartners).not.toHaveBeenCalled();
    expect(latest.menu.status).toBe("list");
    if (latest.menu.status !== "list") return;
    expect(latest.menu.partners.map((p) => [p.id, p.fit, p.facts])).toEqual([["20", null, "5A \u00b7 174"], ["30", null, "5A \u00b7 174"]]);
    expect(latest.menu.partners[0]?.tip).toContain("closeness 91");
    expect(latest.menu.partners[0]?.tip).not.toContain("ear");
    // A transition has no figures to head, so no header.
    expect("columns" in latest.menu).toBe(false);
  });

  it("does not complain that a transition has no ear percentage", async () => {
    transitionPartners.mockResolvedValue(answer({ partners: [partner("20", null), partner("30", null)] }));
    render(transitions());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.note).toBeUndefined();

    // What else the answer says is said for a transition as for a double.
    act(() => latest.reset());
    transitionPartners.mockResolvedValueOnce(answer({ partners: [partner("20", null)], missing: 2, proPending: true }));
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu.status === "list" && latest.menu.note).toBe("2 more not in this library \u00b7 the order may still improve");
    act(() => latest.reset());
    transitionPartners.mockResolvedValueOnce(answer({ partners: [], issue: "the seed has no key or BPM" }));
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu).toEqual({ status: "list", partners: [], note: "the seed has no key or BPM" });
  });

  it("asks for as many transitions as Preferences say", async () => {
    transitionPartners.mockResolvedValue(answer({ partners: [partner("20", null)] }));
    render(deps({ kind: "transition", count: 40 }));
    act(() => latest.start("10"));
    await settle();
    expect(transitionPartners).toHaveBeenCalledWith("10", 40);
    expect(doublePartners).not.toHaveBeenCalled();
  });

  it("still asks for doubles when it is not told otherwise, and says nothing about transitions", async () => {
    doublePartners.mockResolvedValue(answer());
    render(deps());
    act(() => latest.start("10"));
    await settle();
    expect(doublePartners).toHaveBeenCalledWith("10", 10);
    expect(transitionPartners).not.toHaveBeenCalled();
  });

  it("goes on as the doubles do: which player, loading the picked track, back, and trying again", async () => {
    transitionPartners.mockRejectedValueOnce({ kind: "notFound", message: "Double Possibilities is not running" });
    transitionPartners.mockResolvedValueOnce(answer({ partners: [partner("20", null), partner("30", null)] }));
    render(transitions());
    act(() => latest.start("10"));
    await settle();
    expect(latest.menu).toMatchObject({ status: "failed", message: expect.stringContaining("not running") });
    act(() => latest.start("10"));
    await settle();
    expect(transitionPartners).toHaveBeenCalledTimes(2);

    act(() => latest.pick("30"));
    expect(latest.menu.status === "where" && latest.menu.targets.map((t) => t.token)).toEqual(["deck1", "deck2", "link1", "link3"]);
    act(() => latest.back());
    expect(latest.menu.status).toBe("list");
    act(() => latest.pick("20"));
    act(() => latest.load("deck2"));
    expect(onLoadDeck).toHaveBeenCalledWith("b", expect.objectContaining({ id: "20" }));
    act(() => latest.load("link3"));
    expect(onLoadLink).toHaveBeenCalledWith(3, "20");
  });

  it("drops an answer that comes after the menu was closed", async () => {
    let done: (value: DoublePartners) => void = () => undefined;
    transitionPartners.mockReturnValue(new Promise((resolve) => { done = resolve; }));
    render(transitions());
    act(() => latest.start("10"));
    act(() => latest.reset());
    await act(async () => {
      done(answer());
      await Promise.resolve();
    });
    expect(latest.menu).toEqual({ status: "idle" });
  });
});
