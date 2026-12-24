// Work types: names, the filter bar's order and what "open" means for each (pure, tested).
import type { AgeRating, WorkType } from "./types.ts";

export type OpenIcon = "play" | "headphones" | "book" | "image" | "film" | "folder";

export interface WorkTypeInfo {
  type: WorkType;
  label: string;
  /** The popup's open button. */
  openLabel: string;
  openIcon: OpenIcon;
  /** What the open button does. */
  openHint: string;
}

/** In filter-bar order. */
export const WORK_TYPES: readonly WorkTypeInfo[] = [
  { type: "game", label: "Game", openLabel: "Play", openIcon: "play", openHint: "Starts the game natively or through Proton/Wine." },
  { type: "voice", label: "Voice/ASMR", openLabel: "Listen", openIcon: "headphones", openHint: "Opens the built-in audio player." },
  { type: "manga", label: "Manga", openLabel: "Read", openIcon: "book", openHint: "Opens the pages in the built-in reader." },
  { type: "cg", label: "CG/Illustration", openLabel: "View", openIcon: "image", openHint: "Opens the pictures in the built-in reader." },
  { type: "video", label: "Video", openLabel: "Watch", openIcon: "film", openHint: "Opens the video in your default player." },
  { type: "other", label: "Other", openLabel: "Open folder", openIcon: "folder", openHint: "Opens the work's folder in your file manager." },
];

const BY_TYPE = new Map(WORK_TYPES.map((t) => [t.type, t]));

export function workTypeInfo(type: WorkType): WorkTypeInfo {
  return BY_TYPE.get(type) ?? BY_TYPE.get("other")!;
}

export function isWorkType(v: unknown): v is WorkType {
  return typeof v === "string" && BY_TYPE.has(v as WorkType);
}

export function emptyCounts(): Record<WorkType, number> {
  return { game: 0, voice: 0, manga: 0, cg: 0, video: 0, other: 0 };
}

export function countByType(works: readonly { workType: WorkType }[]): Record<WorkType, number> {
  const counts = emptyCounts();
  for (const w of works) counts[w.workType]++;
  return counts;
}

const AGE_LABEL: Record<AgeRating, string> = { all: "All ages", r15: "R-15", r18: "R-18" };

export function ageLabel(age: AgeRating | null): string {
  return age ? AGE_LABEL[age] : "—";
}
