import { api, errorText } from "../api";
import type { FetchStatus } from "../types";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

/** The background DLsite fetch: progress, and passing its results on to the library. */
class Fetch {
  status = $state<FetchStatus>({ running: false, done: 0, total: 0, current: null, message: null, pending: 0 });

  async start() {
    api.onFetchStatus((s) => {
      // Pauses matter even when nothing is left to continue (an interrupted refresh).
      if (this.status.running && !s.running && s.message && s.message !== "Stopped.") ui.toast(s.message, "error");
      this.status = s;
    });
    api.onWorkChanged((code) => library.workChanged(code));
    await this.reload();
  }

  async reload() {
    await this.run(async () => void (this.status = await api.fetchStatus()));
  }

  stop = () => this.run(() => api.stopFetch());
  resume = () => this.run(() => api.resumeFetch());
  refreshWork = (id: number) => this.run(() => api.refreshWork(id));
  refreshLibrary = () => this.run(() => api.refreshLibrary());

  private async run(f: () => Promise<void>) {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
}

export const fetcher = new Fetch();
