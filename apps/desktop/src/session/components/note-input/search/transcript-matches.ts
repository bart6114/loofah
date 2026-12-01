import type { SearchOptions } from "./matching";

export function indexTranscript(container: HTMLElement) {
  const words: { node: Text; start: number; end: number }[] = [];
  let text = "";
  for (const word of container.querySelectorAll("[data-transcript-word]")) {
    const node = word.firstChild;
    if (!(node instanceof Text) || !node.length) continue;
    if (words.length) text += " ";
    const start = text.length;
    text += node.data;
    words.push({ node, start, end: text.length });
  }
  return { text, words };
}

export function findTranscriptMatches(
  { text, words }: ReturnType<typeof indexTranscript>,
  query: string,
  { caseSensitive, wholeWord }: SearchOptions,
): Range[][] {
  const literal = query.trim().normalize("NFC");
  if (!literal) return [];
  const escaped = literal.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const pattern = new RegExp(escaped, caseSensitive ? "gu" : "giu");
  const matches: Range[][] = [];
  let wordIndex = 0;
  for (const match of text.matchAll(pattern)) {
    const start = match.index!;
    const end = start + match[0].length;
    if (
      wholeWord &&
      (/\w/.test(text[start - 1] ?? "") || /\w/.test(text[end] ?? ""))
    )
      continue;
    while (words[wordIndex] && words[wordIndex].end <= start) wordIndex++;
    const ranges: Range[] = [];
    // Separate ranges exclude speaker labels and timestamps between segments.
    for (let i = wordIndex; i < words.length && words[i].start < end; i++) {
      const word = words[i];
      const range = new Range();
      range.setStart(word.node, Math.max(start - word.start, 0));
      range.setEnd(word.node, Math.min(end, word.end) - word.start);
      ranges.push(range);
    }
    matches.push(ranges);
  }
  return matches;
}
