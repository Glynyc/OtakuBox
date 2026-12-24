// Cover blur rule (pure, tested).
import type { AgeRating } from "./types.ts";

/**
 * Whether a cover is blurred: R-18 ones when the setting is on. The setting is for screen
 * sharing, so a real image whose rating is unknown (set by hand) counts as R-18 too.
 */
export function coverBlur(ageRating: AgeRating | null, blurAdultCovers: boolean, hasImage = true): "r18" | null {
  if (!blurAdultCovers) return null;
  return ageRating === "r18" || (ageRating === null && hasImage) ? "r18" : null;
}
