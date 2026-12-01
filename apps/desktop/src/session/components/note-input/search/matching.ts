function isWordBoundary(text: string, index: number): boolean {
  if (index < 0 || index >= text.length) return true;
  return !/\w/.test(text[index]);
}

export interface SearchOptions {
  caseSensitive: boolean;
  wholeWord: boolean;
}

export function prepareQuery(query: string, caseSensitive: boolean): string {
  const trimmed = query.trim().normalize("NFC");
  return caseSensitive ? trimmed : trimmed.toLowerCase();
}

export function prepareText(text: string, caseSensitive: boolean): string {
  const normalized = text.normalize("NFC");
  return caseSensitive ? normalized : normalized.toLowerCase();
}

export function findOccurrences(
  text: string,
  query: string,
  wholeWord: boolean,
): number[] {
  const indices: number[] = [];
  let from = 0;
  while (from <= text.length - query.length) {
    const idx = text.indexOf(query, from);
    if (idx === -1) break;
    if (wholeWord) {
      const beforeOk = isWordBoundary(text, idx - 1);
      const afterOk = isWordBoundary(text, idx + query.length);
      if (beforeOk && afterOk) {
        indices.push(idx);
      }
    } else {
      indices.push(idx);
    }
    from = idx + 1;
  }
  return indices;
}

export function getEditorMatches(
  proseMirror: HTMLElement,
  prepared: string,
  opts: SearchOptions,
): HTMLElement[] {
  const blocks = Array.from(
    proseMirror.querySelectorAll<HTMLElement>(
      "p, h1, h2, h3, h4, h5, h6, li, blockquote, td, th",
    ),
  );

  const result: HTMLElement[] = [];

  for (const block of blocks) {
    const text = prepareText(block.textContent || "", opts.caseSensitive);
    const indices = findOccurrences(text, prepared, opts.wholeWord);
    for (const _ of indices) {
      result.push(block);
    }
  }

  return result;
}
