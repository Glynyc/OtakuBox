// Which title and language to show (pure, tested). Japanese always exists; English only sometimes.
import type { TitleLanguage } from "./types.ts";

interface Titled {
  titleJa: string;
  titleEn: string | null;
  customTitle?: string | null;
}

/** The title set by hand, else the preferred language's, falling back to Japanese. */
export function displayTitle(work: Titled, prefer: TitleLanguage): string {
  return work.customTitle?.trim() || localized(work.titleJa, work.titleEn, prefer);
}

/** The popup's second line: the other language's title (under a title set by hand, the usual one), or null when it adds nothing. */
export function secondaryTitle(work: Titled, prefer: TitleLanguage): string | null {
  const main = displayTitle(work, prefer);
  const other = work.customTitle?.trim()
    ? localized(work.titleJa, work.titleEn, prefer)
    : prefer === "en"
      ? work.titleJa
      : work.titleEn?.trim() || null;
  return other && other !== main ? other : null;
}

/** The English text if that's preferred and there is one, else the Japanese. */
export function localized<T extends string | null>(ja: T, en: string | null, prefer: TitleLanguage): T | string {
  return (prefer === "en" && en?.trim()) || ja;
}

export function localizedList(ja: string[], en: string[], prefer: TitleLanguage): string[] {
  return prefer === "en" && en.length ? en : ja;
}
