import { Fragment, memo, useMemo } from "react";

import { cn } from "@hypr/utils";

import { SegmentHeader } from "./segment-header";
import {
  type ChannelAssignmentState,
  EMPTY_CHANNEL_ASSIGNMENT_STATE,
} from "./speaker-assign";
import { getActiveLineIndex, groupWordsIntoLines } from "./utils";
import { WordSpan } from "./word-span";

import type { Person } from "~/people/queries";
import type { Segment, SegmentWord } from "~/stt/live-segment";

const EMPTY_PEOPLE: readonly Person[] = [];

function getSegmentTimeRange(
  segment: Segment,
  offsetMs: number,
): { start: number; end: number } | null {
  const words = segment.words;
  if (words.length === 0) return null;
  return {
    start: offsetMs + (words[0].start_ms ?? 0),
    end: offsetMs + (words[words.length - 1].end_ms ?? 0),
  };
}

export const SegmentRenderer = memo(
  ({
    segment,
    offsetMs,
    transcriptId,
    speakerLabel = "Speaker",
    people = EMPTY_PEOPLE,
    channelAssignmentState = EMPTY_CHANNEL_ASSIGNMENT_STATE,
    recording = false,
    currentMs,
    seekAndPlay,
    audioExists,
  }: {
    segment: Segment;
    offsetMs: number;
    transcriptId: string;
    speakerLabel?: string;
    people?: readonly Person[];
    channelAssignmentState?: ChannelAssignmentState;
    recording?: boolean;
    currentMs: number;
    seekAndPlay: (word: SegmentWord) => void;
    audioExists: boolean;
  }) => {
    const lines = useMemo(
      () => groupWordsIntoLines(segment.words),
      [segment.words],
    );
    return (
      <section>
        <SegmentHeader
          segment={segment}
          transcriptId={transcriptId}
          label={speakerLabel}
          people={people}
          channelAssignmentState={channelAssignmentState}
          recording={recording}
        />

        <div
          className={cn([
            "overflow-wrap-anywhere mt-1.5 text-[15px] leading-[24px] wrap-break-word",
            "select-text-deep",
          ])}
        >
          {lines.map((line, lineIdx) => {
            const lineStartMs = offsetMs + line.startMs;
            const lineEndMs = offsetMs + line.endMs;
            const isCurrentLine =
              audioExists &&
              currentMs > 0 &&
              currentMs >= lineStartMs &&
              currentMs <= lineEndMs;

            return (
              <span
                key={line.words[0]?.id ?? `line-${lineIdx}`}
                data-line-current={isCurrentLine ? "true" : undefined}
                data-line-start={audioExists ? lineStartMs : undefined}
                data-line-end={audioExists ? lineEndMs : undefined}
                className={cn([
                  "-mx-0.5 rounded-xs px-0.5",
                  "data-[line-current=true]:bg-brand/10 dark:data-[line-current=true]:bg-brand/20",
                ])}
              >
                {lineIdx > 0 ? " " : null}
                {line.words.map((word, idx) => (
                  <Fragment key={word.id ?? `${word.start_ms}-${idx}`}>
                    {idx > 0 ? " " : null}
                    <WordSpan
                      word={word}
                      displayText={word.text.trim().normalize("NFC")}
                      audioExists={audioExists}
                      onClickWord={seekAndPlay}
                    />
                  </Fragment>
                ))}
              </span>
            );
          })}
        </div>
      </section>
    );
  },
  (prev, next) => {
    if (
      prev.segment !== next.segment ||
      prev.offsetMs !== next.offsetMs ||
      prev.transcriptId !== next.transcriptId ||
      prev.speakerLabel !== next.speakerLabel ||
      prev.people !== next.people ||
      prev.channelAssignmentState !== next.channelAssignmentState ||
      prev.recording !== next.recording ||
      prev.audioExists !== next.audioExists ||
      prev.seekAndPlay !== next.seekAndPlay
    ) {
      return false;
    }

    if (prev.currentMs === next.currentMs) return true;

    const range = getSegmentTimeRange(prev.segment, prev.offsetMs);
    if (!range) return true;

    const prevInRange =
      prev.currentMs > 0 &&
      prev.currentMs >= range.start &&
      prev.currentMs <= range.end;
    const nextInRange =
      next.currentMs > 0 &&
      next.currentMs >= range.start &&
      next.currentMs <= range.end;

    if (!prevInRange && !nextInRange) return true;

    return (
      getActiveLineIndex(prev.segment.words, prev.offsetMs, prev.currentMs) ===
      getActiveLineIndex(next.segment.words, next.offsetMs, next.currentMs)
    );
  },
);
