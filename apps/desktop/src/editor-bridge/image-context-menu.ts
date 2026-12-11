import { LogicalPosition } from "@tauri-apps/api/dpi";
import { writeImage, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { fetch as tauriFetch } from "@tauri-apps/plugin-http";
import type { MouseEvent } from "react";

import { sonnerToast } from "@hypr/ui/components/ui/toast";

import { showNativeContextMenu } from "~/shared/hooks/useNativeContextMenu";

export function showImageContextMenu(
  event: MouseEvent,
  { src, path }: { src: string; path?: string },
) {
  void showNativeContextMenu(
    [
      {
        id: "copy-image",
        text: "Copy Image",
        action: () => {
          void copyImage(src).catch((error) => {
            console.error("Failed to copy image", error);
            sonnerToast.error("Could not copy image");
          });
        },
      },
      {
        id: "copy-image-location",
        text: "Copy Image Location",
        action: () => {
          void writeText(path ?? imageLocation(src)).catch((error) => {
            console.error("Failed to copy image location", error);
            sonnerToast.error("Could not copy image location");
          });
        },
      },
    ],
    event,
    new LogicalPosition(event.clientX, event.clientY),
  ).catch((error) => console.error("Failed to open image context menu", error));
}

function imageLocation(src: string) {
  try {
    const url = new URL(src);
    if (
      (url.protocol === "asset:" && url.hostname === "localhost") ||
      url.origin === "http://asset.localhost" ||
      url.origin === "https://asset.localhost"
    ) {
      return decodeURIComponent(url.pathname.slice(1));
    }
  } catch {
    return src;
  }
  return src;
}

async function copyImage(src: string) {
  const response = await fetch(src).catch((error) => {
    // Images can be displayed cross-origin even when browser fetch is blocked.
    const url = new URL(src);
    if (
      (url.protocol === "http:" || url.protocol === "https:") &&
      url.hostname !== "asset.localhost"
    ) {
      return tauriFetch(src);
    }
    throw error;
  });
  if (!response.ok)
    throw new Error(`Image request failed (${response.status})`);

  const objectUrl = URL.createObjectURL(await response.blob());
  try {
    const image = new Image();
    image.src = objectUrl;
    await image.decode();

    // Encode the natural-size bitmap as PNG for the native clipboard plugin.
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Could not create an image canvas");
    context.drawImage(image, 0, 0);

    const png = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((blob) => {
        if (blob) resolve(blob);
        else reject(new Error("Could not encode the image"));
      });
    });
    await writeImage(new Uint8Array(await png.arrayBuffer()));
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}
