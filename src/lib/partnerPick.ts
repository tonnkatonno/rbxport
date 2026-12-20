/**
 * What the second of two lists of doubles is picked by, and how a menu entry says what its list was picked by.
 *
 * Fork only. A user who asks for two lists of doubles (Preferences › Advanced › Double Possibilities) has the one picked by what
 * the preferences say, and a second picked by the other figure, so both can be looked at side by side.
 */
import type { PartnerPick } from "@/ipc/types";

/**
 * What the second list is picked by: the other of the ear's percentage and the pair score, so the two lists differ; after a random
 * list, the ear's percentage. The backend says the same (`double_partners.rs`, `Pick::other`): it asks the searcher for the list.
 */
export function otherPick(pick: PartnerPick): PartnerPick {
  return pick === "ear" ? "score" : "ear";
}

/** How an entry of the track menu says what its list is picked by, in brackets after the name: `by ear %`, `by score`, `random`. */
export function pickedByWords(pick: PartnerPick): string {
  return pick === "ear" ? "by ear %" : pick === "score" ? "by score" : "random";
}
