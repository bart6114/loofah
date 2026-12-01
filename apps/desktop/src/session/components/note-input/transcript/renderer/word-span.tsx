import { memo } from "react";

import { cn } from "@hypr/utils";

import type { SegmentWord } from "~/stt/live-segment";
import { isTranscriptWordSeekable } from "~/stt/timing";

interface WordSpanProps {
  word: SegmentWord;
  displayText: string;
  audioExists: boolean;
  onClickWord: (word: SegmentWord) => void;
}

export const WordSpan = memo(function WordSpan(props: WordSpanProps) {
  const canSeek = props.audioExists && isTranscriptWordSeekable(props.word);
  const className = cn([
    canSeek && "hover:bg-accent/60 cursor-pointer",
    !props.word.is_final && ["opacity-60", "italic"],
  ]);

  return (
    <span
      onClick={() => canSeek && props.onClickWord(props.word)}
      className={className}
      data-transcript-word
      data-word-id={props.word.id}
    >
      {props.displayText}
    </span>
  );
});
