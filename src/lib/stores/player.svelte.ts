import { api, errorText } from "../api";
import type { NowPlaying, PlayerAction, PlayerState } from "../types";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

/** The audio player's state. It plays in the backend, so it goes on whatever the page shows. */
class Player {
  state = $state.raw<PlayerState>({ now: null, volume: 1, speed: 1, loop: "off", slowVideos: true });
  /** The work whose track list the popup should show. */
  tracksOf = $state<number | null>(null);

  get now(): NowPlaying | null {
    return this.state.now;
  }

  async start() {
    api.onPlayerChanged((s) => (this.state = s));
    await this.#try(async () => (this.state = await api.playerState()));
  }

  do(action: PlayerAction) {
    void this.#try(() => api.playerDo(action));
  }

  listen(installId: number, revision: number, version: number, track: number, resume = false) {
    return this.#try(() => api.listen(installId, revision, version, track, resume));
  }

  /** Opens a work's popup at its track list. */
  showTracks(workId: number) {
    this.tracksOf = workId;
    library.open(workId);
  }

  async #try(f: () => Promise<unknown>) {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
}

export const player = new Player();
