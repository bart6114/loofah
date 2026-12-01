import {
  createContext,
  useCallback,
  useContext,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { useHotkeys } from "react-hotkeys-hook";

import { getEditorMatches, prepareQuery, type SearchOptions } from "./matching";
import { findTranscriptMatches, indexTranscript } from "./transcript-matches";

import type { EditorView } from "~/store/zustand/tabs/schema";

const hotkeys = {
  enableOnFormTags: true,
  enableOnContentEditable: true,
  preventDefault: true,
  ignoreEventWhen: (event: KeyboardEvent) =>
    event.target instanceof Element &&
    Boolean(
      event.target.closest(
        '[role="dialog"], [role="alertdialog"], [aria-modal="true"], [cmdk-root]',
      ),
    ),
};

function useSessionSearch(view: EditorView["type"]) {
  const transcript = view === "transcript";
  const editor = view === "raw" || view === "enhanced";
  const scopeRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const findButtonRef = useRef<HTMLButtonElement>(null);
  const [isVisible, setVisible] = useState(false);
  const [query, updateQuery] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [wholeWord, setWholeWord] = useState(false);
  const [showReplace, setShowReplace] = useState(false);
  const [replaceQuery, setReplaceQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const options = useMemo(
    () => ({ caseSensitive, wholeWord }),
    [caseSensitive, wholeWord],
  );

  const close = useCallback(() => {
    setVisible(false);
    updateQuery("");
    setCaseSensitive(false);
    setWholeWord(false);
    setShowReplace(false);
    setReplaceQuery("");
    setSelected(0);
  }, []);
  const open = () => {
    setVisible(true);
    inputRef.current?.focus();
    inputRef.current?.select();
  };
  const dismiss = () => {
    close();
    findButtonRef.current?.focus();
  };
  useHotkeys(
    "mod+f",
    () => {
      if (editor && isVisible) close();
      else open();
    },
    { ...hotkeys, enabled: transcript || editor },
    [editor, isVisible],
  );
  useHotkeys(
    "mod+h",
    () => {
      setVisible(true);
      setShowReplace((value) => !value);
    },
    { ...hotkeys, enabled: editor },
    [],
  );
  useHotkeys("esc", dismiss, { ...hotkeys, enabled: isVisible }, [close]);

  const deferredQuery = useDeferredValue(query);
  const transcriptMatches = useTranscriptMatches(
    scopeRef,
    transcript && isVisible,
    deferredQuery,
    options,
  );
  const [editorMatches, setEditorMatches] = useState<HTMLElement[]>([]);
  useEffect(() => {
    if (!editor) return;
    const prose = scopeRef.current?.querySelector<HTMLElement>(".ProseMirror");
    const prepared = prepareQuery(query, caseSensitive);
    setEditorMatches(
      prose && prepared ? getEditorMatches(prose, prepared, options) : [],
    );
  }, [editor, query, caseSensitive, options]);

  const totalMatches = transcript
    ? transcriptMatches.length
    : editorMatches.length;
  const currentMatchIndex = Math.max(0, Math.min(selected, totalMatches - 1));
  const activeRanges = transcriptMatches[currentMatchIndex];
  const editorMatch = editorMatches[currentMatchIndex];
  useEffect(() => {
    if (!transcript && editorMatch)
      editorMatch.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [transcript, editorMatch, currentMatchIndex]);

  useEffect(() => {
    if (!activeRanges) return;
    const active = new Highlight();
    active.priority = 1;
    for (const range of activeRanges) active.add(range.cloneRange());
    CSS.highlights.set("transcript-active", active);

    return () => {
      CSS.highlights.delete("transcript-active");
    };
  }, [activeRanges]);

  const firstRange = activeRanges?.[0];
  const anchor = firstRange?.startContainer;
  const offset = firstRange?.startOffset;
  useEffect(() => {
    const word = anchor?.parentElement;
    if (!anchor || !word) return;
    word.scrollIntoView({ block: "center" });
    // An imported subtitle cue can occupy a single word span several screens tall.
    const viewport = word.closest<HTMLElement>("[data-transcript-container]");
    if (
      viewport &&
      word.getBoundingClientRect().height > viewport.clientHeight &&
      offset !== undefined
    ) {
      const cursor = new Range();
      cursor.setStart(anchor, offset);
      cursor.collapse(true);
      viewport.scrollTop +=
        cursor.getBoundingClientRect().top -
        viewport.getBoundingClientRect().top -
        viewport.clientHeight / 2;
    }
  }, [anchor, offset]);

  const navigate = (direction: number) => {
    if (totalMatches)
      setSelected(
        (index) =>
          (Math.min(index, totalMatches - 1) + direction + totalMatches) %
          totalMatches,
      );
  };
  return {
    scopeRef,
    inputRef,
    findButtonRef,
    transcript,
    query,
    isVisible,
    currentMatchIndex,
    totalMatches,
    caseSensitive,
    wholeWord,
    showReplace,
    replaceQuery,
    open,
    close,
    dismiss,
    onNext: () => navigate(1),
    onPrev: () => navigate(-1),
    setQuery: (value: string) => {
      updateQuery(value);
      setSelected(0);
    },
    toggleCaseSensitive: () => {
      setCaseSensitive((value) => !value);
      setSelected(0);
    },
    toggleWholeWord: () => {
      setWholeWord((value) => !value);
      setSelected(0);
    },
    toggleReplace: () => setShowReplace((value) => !value),
    setReplaceQuery,
  };
}

function useTranscriptMatches(
  scope: RefObject<HTMLDivElement | null>,
  enabled: boolean,
  query: string,
  options: SearchOptions,
) {
  const [index, setIndex] = useState<ReturnType<typeof indexTranscript> | null>(
    null,
  );
  useEffect(() => {
    const container = scope.current;
    if (!enabled || !container) return;
    const rebuild = () => setIndex(indexTranscript(container));
    rebuild();
    const observer = new MutationObserver(rebuild);
    observer.observe(container, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    return () => {
      observer.disconnect();
      setIndex(null);
    };
  }, [enabled, scope]);
  const matches = useMemo(
    () =>
      enabled && index ? findTranscriptMatches(index, query, options) : [],
    [enabled, index, query, options],
  );
  useEffect(() => {
    if (!matches.length) return;
    const highlight = new Highlight();
    for (const match of matches)
      for (const range of match) highlight.add(range);
    CSS.highlights.set("transcript-matches", highlight);
    return () => {
      CSS.highlights.delete("transcript-matches");
    };
  }, [matches]);
  return matches;
}

const SearchContext = createContext<ReturnType<typeof useSessionSearch> | null>(
  null,
);

export function useSearch() {
  return useContext(SearchContext);
}

export function SearchProvider({
  view,
  children,
}: {
  view: EditorView["type"];
  children: React.ReactNode;
}) {
  const search = useSessionSearch(view);
  return (
    <SearchContext.Provider value={search}>{children}</SearchContext.Provider>
  );
}
