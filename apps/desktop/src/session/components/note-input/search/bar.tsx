import { Trans, useLingui } from "@lingui/react/macro";
import { platform } from "@tauri-apps/plugin-os";
import {
  ALargeSmallIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  ReplaceAllIcon,
  ReplaceIcon,
  WholeWordIcon,
  XIcon,
} from "lucide-react";
import { useEffect, useRef } from "react";

import type { NoteEditorRef } from "@hypr/editor/note";
import { Kbd } from "@hypr/ui/components/ui/kbd";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@hypr/ui/components/ui/tooltip";
import { cn } from "@hypr/utils";

import { useSearch } from "./context";

import { useMountEffect } from "~/shared/hooks/useMountEffect";

function ToggleButton({
  active,
  onClick,
  tooltip,
  children,
}: {
  active: boolean;
  onClick: () => void;
  tooltip: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          onClick={onClick}
          className={cn([
            "rounded-sm p-0.5 transition-none",
            active
              ? "bg-accent text-muted-foreground"
              : "text-muted-foreground hover:bg-accent hover:text-muted-foreground",
          ])}
        >
          {children}
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="flex items-center gap-2">
        {tooltip}
      </TooltipContent>
    </Tooltip>
  );
}

function IconButton({
  label,
  onClick,
  disabled,
  tooltip,
  children,
}: {
  onClick: () => void;
  disabled?: boolean;
  label?: string;
  tooltip: React.ReactNode;
  children: React.ReactNode;
}) {
  const btn = (
    <button
      onClick={onClick}
      aria-label={label}
      disabled={disabled}
      className={cn([
        "rounded-sm p-0.5 transition-none",
        disabled
          ? "text-muted-foreground/70 cursor-not-allowed"
          : "text-muted-foreground hover:bg-accent",
      ])}
    >
      {children}
    </button>
  );

  if (disabled) return btn;

  return (
    <Tooltip>
      <TooltipTrigger asChild>{btn}</TooltipTrigger>
      <TooltipContent side="bottom" className="flex items-center gap-2">
        {tooltip}
      </TooltipContent>
    </Tooltip>
  );
}

export function SearchBar({
  editorRef,
}: {
  editorRef: React.RefObject<NoteEditorRef | null>;
}) {
  const { t } = useLingui();
  const search = useSearch();
  const searchInputRef = search?.inputRef;
  const replaceInputRef = useRef<HTMLInputElement>(null);

  useMountEffect(() => {
    searchInputRef?.current?.focus();

    const editor = search?.transcript ? null : editorRef.current;
    return () => editor?.commands.setSearch("", false);
  });

  useEffect(() => {
    if (search?.showReplace && !search.transcript) {
      replaceInputRef.current?.focus();
    }
  }, [search?.showReplace, search?.transcript]);

  if (!search) {
    return null;
  }

  const {
    query,
    currentMatchIndex,
    totalMatches,
    onNext,
    onPrev,
    caseSensitive,
    wholeWord,
    showReplace,
    replaceQuery,
    toggleWholeWord,
    toggleReplace,
    setReplaceQuery,
  } = search;

  const commands = search.transcript ? undefined : editorRef.current?.commands;

  const setQuery = (q: string) => {
    search.setQuery(q);
    commands?.setSearch(q, caseSensitive);
  };

  const toggleCaseSensitive = () => {
    search.toggleCaseSensitive();
    commands?.setSearch(query, !caseSensitive);
  };

  const close = () => {
    search.dismiss();
    commands?.setSearch("", false);
  };

  const replaceCurrent = () => {
    if (!query || totalMatches === 0) return;
    commands?.replace({
      query,
      replacement: replaceQuery,
      caseSensitive,
      wholeWord,
      all: false,
      matchIndex: currentMatchIndex,
    });
  };

  const replaceAll = () => {
    if (!query) return;
    commands?.replace({
      query,
      replacement: replaceQuery,
      caseSensitive,
      wholeWord,
      all: true,
      matchIndex: 0,
    });
  };

  const handleSearchKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      if (e.shiftKey) {
        onPrev();
      } else {
        onNext();
      }
    }
  };

  const handleReplaceKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      if (e.metaKey || e.ctrlKey) {
        replaceAll();
      } else {
        replaceCurrent();
      }
    }
  };

  const displayCount =
    search.transcript && totalMatches === 0
      ? query.trim()
        ? "No matches"
        : ""
      : totalMatches > 0
        ? `${currentMatchIndex + 1}/${totalMatches}`
        : "0/0";

  return (
    <div className="flex flex-col gap-1">
      <div className="bg-muted flex h-7 items-center gap-1.5 rounded-lg px-2">
        <input
          ref={searchInputRef}
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleSearchKeyDown}
          aria-label={search.transcript ? "Find in transcript" : t`Search...`}
          placeholder={t`Search...`}
          className="placeholder:text-muted-foreground h-full min-w-0 flex-1 bg-transparent text-xs focus:outline-hidden"
        />
        <div className="flex items-center gap-0.5">
          <ToggleButton
            active={caseSensitive}
            onClick={toggleCaseSensitive}
            tooltip={t`Match case`}
          >
            <ALargeSmallIcon className="size-3.5" />
          </ToggleButton>
          <ToggleButton
            active={wholeWord}
            onClick={toggleWholeWord}
            tooltip={t`Match whole word`}
          >
            <WholeWordIcon className="size-3.5" />
          </ToggleButton>
          {!search.transcript && (
            <ToggleButton
              active={showReplace}
              onClick={toggleReplace}
              tooltip={
                <>
                  <span>
                    <Trans>Replace</Trans>
                  </span>
                  <Kbd className="animate-kbd-press">
                    {platform() === "windows" ? "Ctrl H" : "⌘ H"}
                  </Kbd>
                </>
              }
            >
              <ReplaceIcon className="size-3.5" />
            </ToggleButton>
          )}
        </div>
        <span
          role="status"
          className="text-muted-foreground text-[10px] whitespace-nowrap tabular-nums"
        >
          {displayCount}
        </span>
        <div className="flex items-center">
          <IconButton
            label={t`Previous match`}
            onClick={onPrev}
            disabled={totalMatches === 0}
            tooltip={
              <>
                <span>
                  <Trans>Previous match</Trans>
                </span>
                <Kbd className="animate-kbd-press">⇧ ↵</Kbd>
              </>
            }
          >
            <ChevronUpIcon className="size-3.5" />
          </IconButton>
          <IconButton
            label={t`Next match`}
            onClick={onNext}
            disabled={totalMatches === 0}
            tooltip={
              <>
                <span>
                  <Trans>Next match</Trans>
                </span>
                <Kbd className="animate-kbd-press">↵</Kbd>
              </>
            }
          >
            <ChevronDownIcon className="size-3.5" />
          </IconButton>
        </div>
        <IconButton
          label={t`Close`}
          onClick={close}
          tooltip={
            <>
              <span>
                <Trans>Close</Trans>
              </span>
              <Kbd className="animate-kbd-press">Esc</Kbd>
            </>
          }
        >
          <XIcon className="size-3.5" />
        </IconButton>
      </div>

      {!search.transcript && showReplace && (
        <div className="bg-muted flex h-7 items-center gap-1.5 rounded-lg px-2">
          <input
            ref={replaceInputRef}
            type="text"
            value={replaceQuery}
            onChange={(e) => setReplaceQuery(e.target.value)}
            onKeyDown={handleReplaceKeyDown}
            placeholder={t`Replace with...`}
            className="placeholder:text-muted-foreground h-full min-w-0 flex-1 bg-transparent text-xs focus:outline-hidden"
          />
          <div className="flex items-center gap-0.5">
            <IconButton
              onClick={replaceCurrent}
              tooltip={
                <>
                  <span>
                    <Trans>Replace</Trans>
                  </span>
                  <Kbd className="animate-kbd-press">↵</Kbd>
                </>
              }
            >
              <ReplaceIcon className="size-3.5" />
            </IconButton>
            <IconButton
              onClick={replaceAll}
              tooltip={
                <>
                  <span>
                    <Trans>Replace all</Trans>
                  </span>
                  <Kbd className="animate-kbd-press">
                    {platform() === "windows" ? "Ctrl ↵" : "⌘ ↵"}
                  </Kbd>
                </>
              }
            >
              <ReplaceAllIcon className="size-3.5" />
            </IconButton>
          </div>
        </div>
      )}
    </div>
  );
}
