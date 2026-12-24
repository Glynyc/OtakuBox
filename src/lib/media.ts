// Cover image sources.
import { convertFileSrc } from "@tauri-apps/api/core";
import type { ImageRef } from "./types";

/** A cached cover file through the asset protocol; null when there isn't one. Covers are never hotlinked. */
export function imageSrc(img: ImageRef | null | undefined): string | null {
  if (!img?.localPath) return null;
  if (img.localPath.startsWith("data:")) return img.localPath;
  try {
    return convertFileSrc(img.localPath);
  } catch {
    return null; // outside Tauri (the ?mock browser backend)
  }
}
