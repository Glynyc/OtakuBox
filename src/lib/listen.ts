// The audio player's texts and choices (pure, tested).
import type { AudioInfo, AudioVersion, ListMode, PlayerNotice, WorkDetail } from "./types.ts";

export const SPEEDS = [0.5, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 2] as const;
export const SLEEP_MINUTES = [15, 30, 45, 60, 90] as const;

/**
 * Which panel opens a work: by its type, or by its files when the type says nothing.
 * `readable`: the files have pages or a PDF.
 */
export function panelFor(work: Pick<WorkDetail, "workType" | "typeKnown">, guess: AudioInfo["guess"], readable = true): "game" | "audio" | "read" | "other" {
  const plays = guess === "voice" || guess === "video";
  if (work.workType === "game") return "game";
  if (work.workType === "voice" || work.workType === "video") return "audio";
  // Some CG works are only videos.
  if (work.workType === "manga" || work.workType === "cg") return plays && !readable ? "audio" : "read";
  if (!work.typeKnown) return guess === "game" ? "game" : plays ? "audio" : guess === "manga" ? "read" : "other";
  // DLsite's "other" includes music and tools.
  if (work.workType === "other" && guess === "voice") return "audio";
  return "other";
}

/** The work's only video, which Watch opens directly. null: none, or several to pick from. */
export function onlyVideo(versions: readonly Pick<AudioVersion, "tracks">[]): { version: number; track: number } | null {
  const all = versions.flatMap((v, version) => v.tracks.flatMap((t, track) => (t.video ? [{ version, track }] : [])));
  return all.length === 1 ? all[0] : null;
}

/** What a click on this track does. Audio always plays here, also in a list opened with Watch. */
export function clickMode(mode: ListMode, track: { video: boolean }): ListMode {
  return track.video ? mode : "listen";
}

/** The text under the buttons of a work with only videos. */
export function videoHint(versions: readonly Pick<AudioVersion, "tracks">[], open: ListMode | null): string {
  if (open === "watch") return "Click a video on the left to open it in your video player.";
  if (open === "listen") return "Click a video on the left to play just its sound.";
  if (onlyVideo(versions)) return "Watch opens the video in your video player. Listen shows it here and plays just its sound.";
  return `Both show the list, where you pick ${versions.length > 1 ? "the version and the video" : "the video"}. Watch then opens it in your video player; Listen plays just its sound.`;
}

/** "a、b, a" → ["a", "b"] */
export function splitList(text: string): string[] {
  return [...new Set(text.split(/[,、，\n]/).map((s) => s.trim()).filter(Boolean))];
}

export function joinList(list: readonly string[]): string {
  return list.join(", ");
}

/** Adds to a typed list, unless it's there. */
export function addToList(text: string, name: string): string {
  return joinList(splitList(`${text}, ${name}`));
}

export function noticeText(n: PlayerNotice): string {
  switch (n) {
    case "outputGone":
      return "Paused: the audio output was disconnected. Play continues on the output in use now.";
    case "outputChanged":
      return "Paused: the audio output changed. Play continues on the new one.";
    case "slept":
      return "Paused by the sleep timer.";
  }
}

/** Why a speed can't be chosen, or null. */
export function speedBlocked(speed: number, video: boolean, slowVideos: boolean): string | null {
  return speed < 1 && video && !slowVideos
    ? "Slow speeds don't work for videos without this GStreamer plugin: sudo dnf install gstreamer1-plugins-bad-free"
    : null;
}
