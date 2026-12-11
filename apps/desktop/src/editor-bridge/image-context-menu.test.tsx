import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { Blob } from "node:buffer";
import { createRef } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { NoteEditor, type NoteEditorRef } from "@hypr/editor/note";

import { showImageContextMenu } from "./image-context-menu";

const mocks = vi.hoisted(() => ({
  popup: vi.fn(),
  newItem: vi.fn((item: { text: string; action: () => void }) => item),
  writeText: vi.fn(async () => {}),
  writeImage: vi.fn(async () => {}),
}));

vi.mock("@tauri-apps/api/menu", () => ({
  Menu: { new: async () => ({ popup: mocks.popup }) },
  MenuItem: { new: mocks.newItem },
}));

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({
  writeText: mocks.writeText,
  writeImage: mocks.writeImage,
}));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each([
  {
    location: "/Users/Bart/My Vault/Second image.jpg",
    assetOrigin: "asset://localhost",
  },
  {
    location: "C:\\Users\\Bart\\My Vault\\Second image.jpg",
    assetOrigin: "http://asset.localhost",
  },
  { location: "https://example.test/second.jpg" },
])(
  "copies the right-clicked image at $location even with another image selected",
  async ({ location, assetOrigin }) => {
    const secondSrc = assetOrigin
      ? `${assetOrigin}/${encodeURIComponent(location)}`
      : location;
    const png = new Uint8Array([137, 80, 78, 71]);
    const fetch = vi.fn(async () => new Response(png));
    vi.stubGlobal("fetch", fetch);
    vi.stubGlobal(
      "URL",
      class extends URL {
        static createObjectURL = () => "blob:clicked-image";
        static revokeObjectURL = vi.fn();
      },
    );
    vi.stubGlobal(
      "Image",
      class {
        naturalWidth = 240;
        naturalHeight = 120;
        decode = async () => {};
      },
    );
    const drawImage = vi.fn();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      drawImage,
    } as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(
      (callback) => callback(new Blob([png]) as unknown as globalThis.Blob),
    );

    const ref = createRef<NoteEditorRef>();
    render(
      <NoteEditor
        ref={ref}
        initialContent={{
          type: "doc",
          content: [
            {
              type: "image",
              attrs: { alt: "First", src: "https://example.test/first.png" },
            },
            {
              type: "image",
              attrs: assetOrigin
                ? { alt: "Second", attachmentId: "two" }
                : { alt: "Second", src: secondSrc },
            },
          ],
        }}
        resolveAttachment={(id) =>
          id === "two" ? { src: secondSrc, path: location } : null
        }
        onImageContextMenu={showImageContextMenu}
        enforceTitleHeading={false}
        showFormatToolbar={false}
        showSlashCommand={false}
      />,
    );

    const selection = ref.current?.view?.state.selection;
    expect(selection).toMatchObject({ from: 0, to: 1 });
    const image = screen.getByRole("img", { name: "Second" });
    expect(fireEvent.contextMenu(image, { clientX: 120, clientY: 210 })).toBe(
      false,
    );
    await waitFor(() =>
      expect(mocks.popup).toHaveBeenCalledWith(
        expect.objectContaining({ x: 120, y: 210 }),
      ),
    );

    const [copyImage, copyLocation] = mocks.newItem.mock.calls.map(
      ([item]) => item,
    );
    expect(copyImage.text).toBe("Copy Image");
    expect(copyLocation.text).toBe("Copy Image Location");
    copyLocation.action();
    expect(mocks.writeText).toHaveBeenCalledWith(location);

    copyImage.action();
    await waitFor(() => expect(mocks.writeImage).toHaveBeenCalledWith(png));
    expect(fetch).toHaveBeenCalledExactlyOnceWith(secondSrc);
    expect(ref.current?.view?.state.selection).toBe(selection);
  },
);
