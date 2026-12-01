import { render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { SegmentRenderer } from "./segment";

import type { Segment, SegmentWord } from "~/stt/live-segment";

const mocks = vi.hoisted(() => ({
  wordSpan: vi.fn(({ displayText }: { displayText: string }) => (
    <span>{displayText}</span>
  )),
}));

vi.mock("./segment-header", () => ({
  SegmentHeader: () => null,
}));

vi.mock("./word-span", () => ({
  WordSpan: mocks.wordSpan,
}));

describe("SegmentRenderer", () => {
  beforeEach(() => {
    mocks.wordSpan.mockClear();
  });

  it("keeps spaces between rendered words and lines", () => {
    const segment = createSegment();
    const seekAndPlay = vi.fn();
    const view = render(
      <SegmentRenderer
        segment={segment}
        offsetMs={0}
        transcriptId="transcript-1"
        currentMs={0}
        seekAndPlay={seekAndPlay}
        audioExists
      />,
    );

    expect(view.container.textContent).toBe("First line. Second line.");
  });

  it("skips playback rerenders while the active line is unchanged", () => {
    const segment = createSegment();
    const seekAndPlay = vi.fn();
    const view = render(
      <SegmentRenderer
        segment={segment}
        offsetMs={0}
        transcriptId="transcript-1"
        currentMs={500}
        seekAndPlay={seekAndPlay}
        audioExists
      />,
    );

    expect(mocks.wordSpan).toHaveBeenCalledTimes(4);

    view.rerender(
      <SegmentRenderer
        segment={segment}
        offsetMs={0}
        transcriptId="transcript-1"
        currentMs={700}
        seekAndPlay={seekAndPlay}
        audioExists
      />,
    );

    expect(mocks.wordSpan).toHaveBeenCalledTimes(4);
  });

  it("rerenders playback when the active line changes", () => {
    const segment = createSegment();
    const seekAndPlay = vi.fn();
    const view = render(
      <SegmentRenderer
        segment={segment}
        offsetMs={0}
        transcriptId="transcript-1"
        currentMs={500}
        seekAndPlay={seekAndPlay}
        audioExists
      />,
    );

    expect(mocks.wordSpan).toHaveBeenCalledTimes(4);

    view.rerender(
      <SegmentRenderer
        segment={segment}
        offsetMs={0}
        transcriptId="transcript-1"
        currentMs={1500}
        seekAndPlay={seekAndPlay}
        audioExists
      />,
    );

    expect(mocks.wordSpan).toHaveBeenCalledTimes(8);
  });
});

function createSegment(): Segment {
  return {
    id: "segment-1",
    text: "First line. Second line.",
    start_ms: 100,
    end_ms: 1800,
    key: {
      channel: "MixedCapture",
      speaker_index: null,
      speaker_human_id: null,
    },
    words: [
      createWord("word-1", "First", 100, 300),
      createWord("word-2", "line.", 300, 900),
      createWord("word-3", "Second", 1200, 1400),
      createWord("word-4", "line.", 1400, 1800),
    ],
  };
}

function createWord(
  id: string,
  text: string,
  startMs: number,
  endMs: number,
): SegmentWord {
  return {
    id,
    text,
    start_ms: startMs,
    end_ms: endMs,
    channel: "MixedCapture",
    is_final: true,
  };
}
