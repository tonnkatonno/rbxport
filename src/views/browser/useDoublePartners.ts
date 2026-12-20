/**
 * What stands behind "Calculate 10 Best Double Possibilities" and "Calculate 10
 * Best Transition Possibilities" in the track menu.
 *
 * Fork only. The entry asks the double-drop searcher, which runs next to this
 * program, for the tracks that fit the one right-clicked as a double drop, or
 * (`kind` "transition") for the ones that fit best after it; the menu shows a
 * spinner while it works and then the best ones (ten unless Preferences say
 * otherwise), with their ear's percentage where there is one. Picking one asks which player it goes to: a deck of this
 * window, or a CDJ on the link. The phases are kept here and handed to the menu
 * as data (`DoubleMenu`), so the menu itself stays a list of rows. Each entry
 * has a hook of its own, so one can be open on its list while the other has
 * not been asked.
 */
import { useCallback, useMemo, useRef, useState } from "react";

import { getBackend } from "@/ipc/client";
import type { DeckId, DoublePartner, DoublePartners, PartnerOrder, PartnerPick, RowDto } from "@/ipc/types";
import {
  doublePartnerName,
  type DoubleColumns,
  type DoubleMenu,
  type DoubleMenuPartner,
  type DoubleMenuTarget,
  type PartnerKind,
} from "@/lib/contextMenus";
import { errorMessage } from "@/lib/errorMessage";
import { formatBpm } from "@/lib/format";
import { useEventCallback } from "@/store/useEventCallback";

/** How many partners the entry asks for until Preferences say otherwise. */
const DEFAULT_COUNT = 10;
/** The most decks a layout draws. */
const MAX_DECKS = 2;

type Phase =
  | { at: "idle" }
  | { at: "loading" }
  | { at: "failed"; message: string }
  | { at: "list"; result: DoublePartners }
  | { at: "where"; result: DoublePartners; id: string };

/** A CDJ on the link a track can be sent to. */
export interface DoubleLinkPlayer {
  number: number;
  name: string;
}

export interface DoubleDeps {
  /** Which question the entry asks: doubles unless this says "transition", or "double2" for the second of two lists of doubles. */
  kind?: PartnerKind;
  /** How many partners it asks for: Preferences › Advanced › Double Possibilities. Ten when left out. */
  count?: number;
  /** What the best doubles are picked by and what the list is ordered by (Preferences › Advanced › Double Possibilities), for the header over the figures. */
  pickedBy?: PartnerPick;
  orderedBy?: PartnerOrder;
  /** How many decks the layout draws; the menu offers those and no others. */
  decks: number;
  /** The CDJs on the link. */
  links: readonly DoubleLinkPlayer[];
  onLoadDeck: (deck: DeckId, row: RowDto) => void;
  onLoadLink: (playerNumber: number, trackId: string) => void;
}

export interface DoubleState {
  /** What the entry's submenu shows now. */
  menu: DoubleMenu;
  /** The click on the entry: asks the searcher for `seed`'s partners, once. */
  start: (seed: string) => void;
  /** A partner picked from the list: the menu now asks which player. */
  pick: (trackId: string) => void;
  /** From the question back to the list. */
  back: () => void;
  /** A player chosen (`deck1`, `deck2`, `link3`): the picked partner goes there. */
  load: (token: string) => void;
  /** The menu closed: the next one starts from nothing, and an answer still on its way is dropped. */
  reset: () => void;
}

export function useDoublePartners({
  kind = "double",
  count = DEFAULT_COUNT,
  pickedBy = "ear",
  orderedBy = "ear",
  decks,
  links,
  onLoadDeck,
  onLoadLink,
}: DoubleDeps): DoubleState {
  const phaseRef = useRef<Phase>({ at: "idle" });
  const [phase, setPhase] = useState<Phase>(phaseRef.current);
  /** Which ask an answer belongs to: one that comes after the menu closed is dropped. */
  const ticket = useRef(0);
  const put = useCallback((next: Phase) => {
    phaseRef.current = next;
    setPhase(next);
  }, []);

  const start = useCallback(
    (seed: string) => {
      const here = phaseRef.current;
      // Asking twice would only make the searcher work twice: a click while it
      // works waits, and over a finished list or a question it is the way back.
      if (here.at === "loading" || here.at === "list") return;
      if (here.at === "where") {
        put({ at: "list", result: here.result });
        return;
      }
      const mine = ++ticket.current;
      put({ at: "loading" });
      void (async () => {
        try {
          const backend = await getBackend();
          const result =
            kind === "transition"
              ? await backend.transitionPartners(seed, count)
              : kind === "double2"
                ? await backend.doublePartners(seed, count, true)
                : await backend.doublePartners(seed, count);
          if (ticket.current === mine) put({ at: "list", result });
        } catch (error) {
          if (ticket.current === mine) put({ at: "failed", message: errorMessage(error) });
        }
      })();
    },
    [put, kind, count],
  );

  const pick = useCallback(
    (trackId: string) => {
      const here = phaseRef.current;
      if (here.at === "list" && here.result.partners.some((p) => p.row.id === trackId)) {
        put({ at: "where", result: here.result, id: trackId });
      }
    },
    [put],
  );

  const back = useCallback(() => {
    const here = phaseRef.current;
    if (here.at === "where") put({ at: "list", result: here.result });
  }, [put]);

  const load = useEventCallback((token: string) => {
    const here = phaseRef.current;
    if (here.at !== "where") return;
    const partner = here.result.partners.find((p) => p.row.id === here.id);
    if (!partner) return;
    if (token === "deck1" || token === "deck2") {
      onLoadDeck(token === "deck2" ? "b" : "a", partner.row);
    } else if (token.startsWith("link")) {
      const player = Number(token.slice("link".length));
      if (Number.isInteger(player) && player > 0) onLoadLink(player, partner.row.id);
    }
  });

  const reset = useCallback(() => {
    ticket.current += 1;
    put({ at: "idle" });
  }, [put]);

  const menu = useMemo<DoubleMenu>(() => menuOf(phase, decks, links, kind, pickedBy, orderedBy), [phase, decks, links, kind, pickedBy, orderedBy]);
  return { menu, start, pick, back, load, reset };
}

/** The submenu's data for a phase. */
function menuOf(
  phase: Phase,
  decks: number,
  links: readonly DoubleLinkPlayer[],
  kind: PartnerKind,
  pick: PartnerPick,
  order: PartnerOrder,
): DoubleMenu {
  switch (phase.at) {
    case "idle":
      return { status: "idle" };
    case "loading":
      return { status: "loading" };
    case "failed":
      return { status: "failed", message: phase.message };
    case "list": {
      const note = noteOf(phase.result, kind);
      const narrowing = narrowingOf(phase.result);
      return {
        status: "list",
        partners: phase.result.partners.map(partnerOf),
        // Only a double has figures to head: a transition shows its key and tempo.
        ...(kind !== "transition" ? { columns: columnsOf(phase.result, pick, order) } : {}),
        ...(narrowing ? { narrowing } : {}),
        ...(note ? { note } : {}),
      };
    }
    case "where": {
      const partner = phase.result.partners.find((p) => p.row.id === phase.id);
      if (!partner) return { status: "list", partners: phase.result.partners.map(partnerOf) };
      return { status: "where", partner: partnerOf(partner), targets: targetsOf(decks, links) };
    }
    default:
      return { status: "idle" };
  }
}

/**
 * The header over a list of doubles: the pair score has a column when the searcher worked scores out (it has a trained model), the
 * ear's percentage always has one, and the one the list is ordered by is marked. A pick by score the searcher could not make (no
 * model) was made by the ear's percentage, and the header says that.
 */
function columnsOf(result: DoublePartners, pick: PartnerPick, order: PartnerOrder): DoubleColumns {
  const score = result.scoring?.model === true;
  const by = pick === "score" && score ? "score" : pick === "random" ? "random" : "ear";
  return {
    picked: by === "score" ? "Best by score" : by === "random" ? "Random pick" : "Best by ear %",
    score,
    sortedBy: order === "picked" || (order === "score" && !score) ? null : order,
  };
}

/**
 * The line saying the list kept to the searcher's narrowing (the playlists and folders its review is narrowed to), when it did:
 * so a short list, or one without a track the user knows, is not a mystery. Preferences › Advanced › Double Possibilities
 * turns it off.
 */
function narrowingOf(result: DoublePartners): string | undefined {
  const { narrowing } = result;
  if (!narrowing) return undefined;
  const lists = `${narrowing.playlists} ${narrowing.playlists === 1 ? "playlist / folder" : "playlists / folders"}`;
  return `Narrowed to ${lists} (${narrowing.tracks.toLocaleString("en-US")} ${narrowing.tracks === 1 ? "track" : "tracks"})`;
}

/** What else the answer says: why there is nothing, or what the list leaves out. */
function noteOf(result: DoublePartners, kind: PartnerKind): string | undefined {
  if (result.issue) return result.issue;
  const notes: string[] = [];
  // Only a few hundred tracks have been measured, so most lists of doubles come without a percentage. A transition has
  // none by nature, and a note that says it is missing would be a complaint about nothing.
  if (kind !== "transition" && result.partners.length > 0 && result.partners.every((partner) => partner.fit === null)) {
    notes.push("No ear percentage yet: ordered by key, tempo and energy");
  }
  // What the searcher did about the scores, when it was asked for them.
  const { scoring } = result;
  if (kind !== "transition" && scoring !== null) {
    if (!scoring.model) notes.push("No pair-score model trained yet, so there is no score");
    else if (scoring.pending > 0) notes.push(`${scoring.pending} scores still being worked out: open the list again in a minute`);
  }
  if (result.missing > 0) notes.push(`${result.missing} more not in this library`);
  if (result.proPending && result.partners.length > 0) notes.push("the order may still improve");
  return notes.length > 0 ? notes.join(" · ") : undefined;
}

/** `174` or `172.5`: the tempo without the zeros the table keeps. */
function compactBpm(bpmX100: number): string {
  return Number.isFinite(bpmX100) && bpmX100 > 0 ? String(Math.round(bpmX100) / 100) : "";
}

function partnerOf(partner: DoublePartner): DoubleMenuPartner {
  const { row } = partner;
  const facts = [
    row.key,
    formatBpm(row.bpmX100) && `${formatBpm(row.bpmX100)} BPM`,
    partner.fit === null ? "" : `ear ${Math.round(partner.fit)}%`,
    partner.pairScore === null ? "" : `score ${Math.round(partner.pairScore)}%`,
    `closeness ${Math.round(partner.score)}`,
    partner.keyDistance === null ? "" : `key distance ${partner.keyDistance}`,
    partner.bpmDiffPct === null ? "" : `tempo ${partner.bpmDiffPct}% apart`,
  ].filter((fact) => fact !== "");
  return {
    id: row.id,
    title: row.title,
    artist: row.artist,
    fit: partner.fit,
    pairScore: partner.pairScore,
    facts: [row.key, compactBpm(row.bpmX100)].filter((fact) => fact !== "").join(" · "),
    tip: `${doublePartnerName(row)}\n${facts.join(" · ")}`,
  };
}

function targetsOf(decks: number, links: readonly DoubleLinkPlayer[]): DoubleMenuTarget[] {
  const here = Array.from({ length: Math.max(0, Math.min(decks, MAX_DECKS)) }, (_, index): DoubleMenuTarget => ({
    token: `deck${index + 1}`,
    label: `Player ${index + 1} (this window)`,
  }));
  const linked = links.map((player): DoubleMenuTarget => ({
    token: `link${player.number}`,
    label: `CDJ ${player.number} (LINK)`,
    tip: player.name,
  }));
  return [...here, ...linked];
}
