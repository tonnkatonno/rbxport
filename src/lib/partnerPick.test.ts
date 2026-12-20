import { describe, expect, it } from "vitest";

import { otherPick, pickedByWords } from "./partnerPick";

describe("the second of two lists of doubles", () => {
  it("is picked by the other of the ear's percentage and the score, and by the ear's after a random list", () => {
    expect(otherPick("ear")).toBe("score");
    expect(otherPick("score")).toBe("ear");
    expect(otherPick("random")).toBe("ear");
  });

  it("is named by what it is picked by", () => {
    expect(["ear", "score", "random"].map((pick) => pickedByWords(pick as "ear" | "score" | "random"))).toEqual([
      "by ear %",
      "by score",
      "random",
    ]);
  });
});
