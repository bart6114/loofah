vi.mock("./enhanced/empty-summary", () => ({
  EmptySummary: () => <div>Empty summary</div>,
}));
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Command } from "cmdk";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@hypr/ui/components/ui/tooltip";

import { NoteInput } from ".";
import { SearchProvider } from "./search/context";

import type { EditorView } from "~/store/zustand/tabs/schema";

const hoisted = vi.hoisted(() => ({
  editorTabs: [{ type: "raw" }, { type: "transcript" }] as EditorView[],
  enhancedHasProseMirror: true,
  enhancedEditorProps: [] as Record<string, unknown>[],
  focusAtTrailingEmptyLine: vi.fn(),
  flushPendingChanges: vi.fn(),
  onBeforeTabChange: vi.fn(),
  rawEditorProps: [] as Record<string, unknown>[],
  resetFileDrag: vi.fn(),
  sessionMode: "inactive",
  summaryEditLock: null as null | "recording" | "processing",
  updateSessionTabState: vi.fn(),
}));

vi.mock("~/session/hooks/useSummaryEditLock", () => ({
  useSummaryEditLock: () => hoisted.summaryEditLock,
}));

vi.mock("./enhanced", async () => {
  const React = await vi.importActual<typeof import("react")>("react");

  return {
    Enhanced: React.forwardRef((props: Record<string, unknown>, ref) => {
      hoisted.enhancedEditorProps.push(props);
      React.useImperativeHandle(ref, () => createEditorRef());
      return React.createElement(
        "div",
        { "data-testid": "enhanced-editor" },
        React.createElement("button", { type: "button" }, "Retry summary"),
        hoisted.enhancedHasProseMirror
          ? React.createElement("div", { className: "ProseMirror" })
          : null,
      );
    }),
  };
});

vi.mock("./header", () => ({
  Header: ({
    currentTab,
    editorTabs,
    handleTabChange,
    isTranscribing,
  }: {
    currentTab: EditorView;
    editorTabs: EditorView[];
    handleTabChange: (view: EditorView) => void;
    isTranscribing?: boolean;
  }) => (
    <div>
      <div data-testid="current-tab">{formatEditorView(currentTab)}</div>
      <div data-testid="is-transcribing">{String(isTranscribing)}</div>
      {editorTabs.map((editorTab) => (
        <button
          key={formatEditorView(editorTab)}
          type="button"
          onClick={() => handleTabChange(editorTab)}
        >
          {formatEditorView(editorTab)}
        </button>
      ))}
    </div>
  ),
  useEditorTabs: () => hoisted.editorTabs,
}));

vi.mock("./file-handler", () => ({
  useNoteFileHandlerConfig: () => ({
    fileDragKind: null,
    fileDropTargetProps: {},
    fileHandlerConfig: {},
    resetFileDrag: hoisted.resetFileDrag,
  }),
}));

vi.mock("./raw", async () => {
  const React = await vi.importActual<typeof import("react")>("react");

  return {
    RawEditor: React.forwardRef((props: Record<string, unknown>, ref) => {
      hoisted.rawEditorProps.push(props);
      React.useImperativeHandle(ref, () => createEditorRef());
      return React.createElement(
        "div",
        { "data-testid": "raw-editor" },
        React.createElement("div", {
          className: "ProseMirror",
          "data-testid": "mock-prosemirror",
        }),
      );
    }),
  };
});

vi.mock("./attachments", () => ({ Attachments: () => <div>Attachments</div> }));

vi.mock("./transcript", () => ({
  Transcript: () => (
    <div data-testid="transcript">
      <section>
        <span data-transcript-word>blue</span>
      </section>
      <section>
        <span data-transcript-word>sky</span>
        <span data-transcript-word>blue</span>
        <span data-transcript-word>sky</span>
      </section>
    </div>
  ),
}));

vi.mock("~/session/components/session-date", () => ({
  SessionDate: () => <div data-testid="session-date" />,
}));

vi.mock("~/session/components/session-author-badge", () => ({
  SessionAuthorBadge: () => <div data-testid="session-author-badge" />,
}));

vi.mock("~/session/components/session-people", () => ({
  SessionPeople: () => <div data-testid="session-people" />,
  useSessionPeopleTitleTrailer: () => ({
    element: document.createElement("div"),
    portal: null,
  }),
}));

vi.mock("~/session/components/session-tags", () => ({
  SessionTags: () => <div data-testid="session-tags" />,
}));

vi.mock("~/session/components/shared", () => ({
  useCurrentNoteTab: () => ({ type: "raw" }),
}));

vi.mock("~/session/components/title-input", () => ({
  TitleInput: () => <input data-testid="title-input" />,
}));

vi.mock("~/shared/hooks/useScrollPreservation", () => ({
  useScrollPreservation: () => ({
    onBeforeTabChange: hoisted.onBeforeTabChange,
    scrollRef: { current: null },
  }),
}));

vi.mock("~/store/zustand/tabs", () => ({
  useTabs: vi.fn((selector: (state: unknown) => unknown) =>
    selector({
      updateSessionTabState: hoisted.updateSessionTabState,
    }),
  ),
}));

vi.mock("~/stt/contexts", () => ({
  useListener: (
    selector: (state: {
      getSessionMode: (sessionId: string) => string;
    }) => unknown,
  ) =>
    selector({
      getSessionMode: () => hoisted.sessionMode,
    }),
}));

vi.mock("~/stt/queries", () => ({
  useSessionTranscripts: () => {
    throw new Error("Note chrome must not load transcript words");
  },
}));

function formatEditorView(view: EditorView) {
  return view.type === "enhanced" ? `enhanced:${view.id}` : view.type;
}

function createEditorRef() {
  return {
    view: null,
    flushPendingChanges: hoisted.flushPendingChanges,
    commands: {
      focus: () => {},
      focusAtStart: () => {},
      focusAtTrailingEmptyLine: hoisted.focusAtTrailingEmptyLine,
      focusAtPixelWidth: () => {},
      insertAtStartAndFocus: () => {},
      replaceContent: () => {},
      setSearch: () => {},
      replace: () => {},
    },
  };
}

function renderNoteInput({
  currentTab = { type: "raw" },
  handleTabChange = vi.fn(),
  sessionTitle = "Stored title",
  topAudioPlayer,
}: {
  currentTab?: EditorView;
  handleTabChange?: (view: EditorView) => void;
  sessionTitle?: string;
  topAudioPlayer?: React.ReactNode;
} = {}) {
  return {
    handleTabChange,
    ...render(
      <TooltipProvider>
        <SearchProvider view={currentTab.type}>
          <NoteInput
            tab={{
              active: true,
              id: "session-1",
              pinned: false,
              slotId: "slot-1",
              state: { autoStart: null, view: currentTab },
              type: "sessions",
            }}
            rawMd="stored memo"
            sessionTitle={sessionTitle}
            editorTabs={hoisted.editorTabs}
            currentTab={currentTab}
            handleTabChange={handleTabChange}
            topAudioPlayer={topAudioPlayer}
          />
        </SearchProvider>
      </TooltipProvider>,
    ),
  };
}

describe("NoteInput tab selection", () => {
  afterEach(() => {
    cleanup();
  });

  beforeEach(() => {
    hoisted.editorTabs = [{ type: "raw" }, { type: "transcript" }];
    hoisted.enhancedHasProseMirror = true;
    hoisted.enhancedEditorProps = [];
    hoisted.focusAtTrailingEmptyLine.mockClear();
    hoisted.flushPendingChanges.mockClear();
    hoisted.onBeforeTabChange.mockClear();
    hoisted.rawEditorProps = [];
    hoisted.resetFileDrag.mockClear();
    hoisted.sessionMode = "inactive";
    hoisted.summaryEditLock = null;
    hoisted.updateSessionTabState.mockClear();
  });

  it("does not move the header ahead of the parent tab state", () => {
    const { handleTabChange } = renderNoteInput();

    fireEvent.click(screen.getByRole("button", { name: "transcript" }));

    expect(hoisted.flushPendingChanges).toHaveBeenCalledOnce();
    expect(
      hoisted.flushPendingChanges.mock.invocationCallOrder[0],
    ).toBeLessThan(vi.mocked(handleTabChange).mock.invocationCallOrder[0]);
    expect(handleTabChange).toHaveBeenCalledWith({ type: "transcript" });
    expect(screen.getByTestId("current-tab").textContent).toBe("raw");
  });

  it("switches to the next note view with Command+Option+Right", () => {
    hoisted.editorTabs = [
      { type: "enhanced", id: "summary-1" },
      { type: "raw" },
      { type: "transcript" },
    ];
    const { handleTabChange } = renderNoteInput();

    fireEvent.keyDown(document, {
      key: "ArrowRight",
      code: "ArrowRight",
      metaKey: true,
      altKey: true,
    });

    expect(handleTabChange).toHaveBeenCalledWith({ type: "transcript" });
    expect(hoisted.onBeforeTabChange).toHaveBeenCalledOnce();
  });

  it("switches to the previous note view with Command+Option+Left", () => {
    hoisted.editorTabs = [
      { type: "enhanced", id: "summary-1" },
      { type: "raw" },
      { type: "transcript" },
    ];
    const { handleTabChange } = renderNoteInput();

    fireEvent.keyDown(document, {
      key: "ArrowLeft",
      code: "ArrowLeft",
      metaKey: true,
      altKey: true,
    });

    expect(handleTabChange).toHaveBeenCalledWith({
      type: "enhanced",
      id: "summary-1",
    });
    expect(hoisted.onBeforeTabChange).toHaveBeenCalledOnce();
  });

  it("reflects the parent-selected tab in the header", () => {
    const { rerender, handleTabChange } = renderNoteInput();
    const currentTab = { type: "transcript" } satisfies EditorView;

    rerender(
      <NoteInput
        tab={{
          active: true,
          id: "session-1",
          pinned: false,
          slotId: "slot-1",
          state: { autoStart: null, view: currentTab },
          type: "sessions",
        }}
        rawMd="stored memo"
        sessionTitle="Stored title"
        editorTabs={hoisted.editorTabs}
        currentTab={currentTab}
        handleTabChange={handleTabChange}
      />,
    );

    expect(screen.getByTestId("current-tab").textContent).toBe("transcript");
    expect(screen.getByTestId("transcript")).not.toBeNull();
    expect(screen.queryByTestId("raw-editor")).toBeNull();
  });

  it("shows an editable session title in the transcript view", () => {
    renderNoteInput({ currentTab: { type: "transcript" } });

    expect(screen.getByTestId("title-input")).not.toBeNull();
    expect(screen.getByTestId("transcript")).not.toBeNull();
  });

  it("pins the audio player above the title and transcript", () => {
    renderNoteInput({
      currentTab: { type: "transcript" },
      topAudioPlayer: <div data-testid="top-audio-player" />,
    });

    const title = screen.getByTestId("title-input");
    const player = screen.getByTestId("top-audio-player");
    const transcript = screen.getByTestId("transcript");

    expect(
      player.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      player.compareDocumentPosition(transcript) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("renders the audio player on non-transcript views too", () => {
    renderNoteInput({
      currentTab: { type: "raw" },
      topAudioPlayer: <div data-testid="top-audio-player" />,
    });

    expect(screen.getByTestId("top-audio-player")).not.toBeNull();
  });

  it("does not render a standalone title in the memo view", () => {
    renderNoteInput();

    expect(screen.queryByTestId("title-input")).toBeNull();
  });

  it("does not show the transcript spinner while a meeting is active", () => {
    hoisted.sessionMode = "active";

    renderNoteInput();

    expect(screen.getByTestId("is-transcribing").textContent).toBe("false");
  });

  it("keeps the transcript spinner while finalizing", () => {
    hoisted.sessionMode = "finalizing";

    renderNoteInput();

    expect(screen.getByTestId("is-transcribing").textContent).toBe("true");
  });

  it("keeps the transcript spinner while batch transcription is running", () => {
    hoisted.sessionMode = "running_batch";

    renderNoteInput();

    expect(screen.getByTestId("is-transcribing").textContent).toBe("true");
  });

  it("passes hydrated session content to the memo editor", () => {
    renderNoteInput();

    expect(
      hoisted.rawEditorProps[hoisted.rawEditorProps.length - 1],
    ).toMatchObject({
      rawMd: "stored memo",
      sessionTitle: "Stored title",
    });
  });

  it("passes the hydrated session title to the summary editor", () => {
    hoisted.editorTabs = [
      { type: "enhanced", id: "summary-1" },
      { type: "raw" },
    ];

    renderNoteInput({
      currentTab: { type: "enhanced", id: "summary-1" },
    });

    expect(
      hoisted.enhancedEditorProps[hoisted.enhancedEditorProps.length - 1],
    ).toMatchObject({
      sessionTitle: "Stored title",
    });
  });

  it("focuses the trailing body line when blank editor space is clicked", () => {
    renderNoteInput();

    const scrollContainer = screen.getByTestId("raw-editor").parentElement;
    expect(scrollContainer).not.toBeNull();

    fireEvent.mouseDown(scrollContainer!, { button: 0 });

    expect(hoisted.focusAtTrailingEmptyLine).toHaveBeenCalledTimes(1);
  });

  it("lets ProseMirror handle clicks inside the document", () => {
    renderNoteInput();

    fireEvent.mouseDown(screen.getByTestId("mock-prosemirror"), { button: 0 });

    expect(hoisted.focusAtTrailingEmptyLine).not.toHaveBeenCalled();
  });

  it("preserves controls when the enhanced view has no editor", () => {
    hoisted.editorTabs = [
      { type: "enhanced", id: "summary-1" },
      { type: "raw" },
    ];
    hoisted.enhancedHasProseMirror = false;
    renderNoteInput({
      currentTab: { type: "enhanced", id: "summary-1" },
    });

    const wasNotCancelled = fireEvent.mouseDown(
      screen.getByRole("button", { name: "Retry summary" }),
      { button: 0 },
    );

    expect(wasNotCancelled).toBe(true);
    expect(hoisted.focusAtTrailingEmptyLine).not.toHaveBeenCalled();
  });
});

describe("summary editing during capture", () => {
  afterEach(() => {
    cleanup();
    hoisted.summaryEditLock = null;
  });
  it.each(["recording", "processing"] as const)(
    "locks the summary during %s and offers Note",
    (phase) => {
      hoisted.summaryEditLock = phase;
      const { handleTabChange } = renderNoteInput({
        currentTab: { type: "enhanced", id: "session-1" },
      });
      expect(
        hoisted.enhancedEditorProps[hoisted.enhancedEditorProps.length - 1]
          ?.readOnly,
      ).toBe(true);
      expect(screen.getByRole("status").textContent).toContain(
        "Summary is read-only",
      );
      fireEvent.click(screen.getByRole("button", { name: "Open Note" }));
      expect(handleTabChange).toHaveBeenCalledWith({ type: "raw" });
      expect(hoisted.flushPendingChanges).toHaveBeenCalled();
    },
  );
  it("keeps Note editable during recording", () => {
    hoisted.summaryEditLock = "recording";
    renderNoteInput();
    expect(screen.queryByRole("status")).toBeNull();
    expect(
      hoisted.rawEditorProps[hoisted.rawEditorProps.length - 1]
        ?.fileHandlerConfig,
    ).toBeDefined();
    expect(
      hoisted.rawEditorProps[hoisted.rawEditorProps.length - 1]?.readOnly,
    ).not.toBe(true);
  });
});

describe("session Find", () => {
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it.each(["metaKey", "ctrlKey"])(
    "opens and refocuses transcript Find with %s+F",
    (modifier) => {
      renderNoteInput({ currentTab: { type: "transcript" } });
      const shortcut = () =>
        fireEvent.keyDown(document, {
          key: "f",
          code: "KeyF",
          [modifier]: true,
        });
      shortcut();
      const input = screen.getByRole("textbox", { name: "Find in transcript" });
      expect(document.activeElement).toBe(input);
      screen.getByTestId("title-input").focus();
      shortcut();
      expect(document.activeElement).toBe(input);
      fireEvent.keyDown(input, { key: "Escape", code: "Escape" });
      expect(
        screen.queryByRole("textbox", { name: "Find in transcript" }),
      ).toBeNull();
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "Find in transcript" }),
      );
    },
  );

  it("highlights and navigates exact phrases across segments in the open transcript", async () => {
    const registry = new Map<string, Set<Range>>();
    vi.stubGlobal("Highlight", Set);
    vi.stubGlobal("CSS", { ...globalThis.CSS, highlights: registry });
    const scroll = vi.fn();
    const previous = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = scroll;
    try {
      renderNoteInput({ currentTab: { type: "transcript" } });
      fireEvent.click(
        screen.getByRole("button", { name: "Find in transcript" }),
      );
      const input = screen.getByRole("textbox", { name: "Find in transcript" });
      fireEvent.change(input, { target: { value: "blue sky" } });
      expect(screen.getByRole("status").textContent).toBe("1/2");
      expect([...registry.get("transcript-matches")!].map(String)).toEqual([
        "blue",
        "sky",
        "blue",
        "sky",
      ]);
      const first = [...registry.get("transcript-active")!][0].startContainer;
      fireEvent.keyDown(input, { key: "Enter" });
      expect(screen.getByRole("status").textContent).toBe("2/2");
      expect(
        [...registry.get("transcript-active")!][0].startContainer,
      ).not.toBe(first);
      fireEvent.click(screen.getByRole("button", { name: "Next match" }));
      expect(screen.getByRole("status").textContent).toBe("1/2");
      fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
      expect(screen.getByRole("status").textContent).toBe("2/2");
      expect(scroll).toHaveBeenCalled();
      fireEvent.change(input, { target: { value: "missing" } });
      expect(screen.getByRole("status").textContent).toBe("No matches");
      expect(registry.size).toBe(0);
      expect(
        screen
          .getByRole("button", { name: "Previous match" })
          .hasAttribute("disabled"),
      ).toBe(true);
      fireEvent.keyDown(input, { key: "h", code: "KeyH", ctrlKey: true });
      expect(screen.queryByPlaceholderText("Replace with...")).toBeNull();
      const next = document.createElement("span");
      next.dataset.transcriptWord = "";
      next.textContent = "missing";
      screen.getByTestId("transcript").append(next);
      await screen.findByText("1/1");
    } finally {
      HTMLElement.prototype.scrollIntoView = previous;
    }
  });

  it("keeps Find and Replace available in the note editor", () => {
    renderNoteInput({ currentTab: { type: "raw" } });
    fireEvent.keyDown(document, { key: "h", code: "KeyH", ctrlKey: true });
    expect(screen.getByPlaceholderText("Replace with...")).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Find in transcript" }),
    ).toBeNull();
  });

  it("keeps keyboard focus in the app-wide note search", () => {
    renderNoteInput({ currentTab: { type: "transcript" } });
    render(
      <Command>
        <Command.Input aria-label="Find a note" />
      </Command>,
    );
    const input = screen.getByRole("combobox");
    input.focus();
    expect(
      fireEvent.keyDown(input, { key: "f", code: "KeyF", metaKey: true }),
    ).toBe(true);
    expect(document.activeElement).toBe(input);
    expect(
      screen.queryByRole("textbox", { name: "Find in transcript" }),
    ).toBeNull();
  });

  it("leaves Find unhandled on attachments", () => {
    renderNoteInput({ currentTab: { type: "attachments" } });
    expect(
      fireEvent.keyDown(document, { key: "f", code: "KeyF", ctrlKey: true }),
    ).toBe(true);
    expect(screen.queryByPlaceholderText("Search...")).toBeNull();
  });
});
