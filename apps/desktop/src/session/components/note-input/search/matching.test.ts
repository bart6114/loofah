import { describe, expect, it } from "vitest";

import { findTranscriptMatches, indexTranscript } from "./transcript-matches";

function transcript(...segments: string[][]) {
  const container = document.createElement("div");
  for (const words of segments) {
    const section = document.createElement("section");
    section.textContent = "Speaker";
    container.append(section);
    for (const text of words) {
      const span = document.createElement("span");
      span.dataset.transcriptWord = "";
      span.textContent = text;
      section.append(span);
    }
  }
  return indexTranscript(container);
}

const options = { caseSensitive: false, wholeWord: false };

describe("transcript occurrences", () => {
  it("maps a phrase crossing speakers to the exact word ranges, including words without IDs", () => {
    const index = transcript(["Blue", "blue"], ["sky", "sky"]);
    expect(
      findTranscriptMatches(index, "blue sky", options).map((match) =>
        match.map(String),
      ),
    ).toEqual([["blue", "sky"]]);
    expect(findTranscriptMatches(index, "blue speaker", options)).toEqual([]);
  });

  it("distinguishes occurrences inside one word", () => {
    const matches = findTranscriptMatches(
      transcript(["banana"]),
      "an",
      options,
    );
    expect(
      matches.map(([range]) => [
        String(range),
        range.startOffset,
        range.endOffset,
      ]),
    ).toEqual([
      ["an", 1, 3],
      ["an", 3, 5],
    ]);
  });

  it("respects case, whole words, literal punctuation and empty queries", () => {
    const index = transcript(["[SYNC]", "async", "sync"]);
    expect(
      findTranscriptMatches(index, "sync", { ...options, wholeWord: true }).map(
        (m) => String(m[0]),
      ),
    ).toEqual(["SYNC", "sync"]);
    expect(findTranscriptMatches(index, "[sync]", options)).toHaveLength(1);
    expect(
      findTranscriptMatches(index, "[sync]", {
        ...options,
        caseSensitive: true,
      }),
    ).toHaveLength(0);
    expect(findTranscriptMatches(index, "  ", options)).toHaveLength(0);
  });
});
