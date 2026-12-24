import { SvelteMap } from "svelte/reactivity";
import { api, errorText } from "../api";
import type { Job } from "../types";
import { ui } from "./ui.svelte";

/** After Stop, a game may still ask "Quit?", so "Force close" is only offered after this long. */
const FORCE_AFTER_MS = 5000;

interface Tracked extends Job {
  /** When its `playedS` arrived; the clock counts on from there. */
  at: number;
  stopAt: number | null;
}

/** Running games and installers, by product code: at most one per work. */
class Jobs {
  #running = new SvelteMap<string, Tracked>();
  /** Why the last launch of a work failed, until the next one. */
  failures = new SvelteMap<string, string>();
  /** The last work whose panel data changed (a job ended, say), for the panel to load it again. */
  updated = $state<{ code: string; n: number }>({ code: "", n: 0 });
  #now = $state(Date.now());
  #timer: ReturnType<typeof setInterval> | undefined;

  #update(code: string) {
    this.updated = { code, n: this.updated.n + 1 };
  }

  async start() {
    api.onJobChanged((j) => this.changed(j));
    api.onGameChanged((code) => this.#update(code));
    try {
      for (const j of await api.runningJobs()) this.changed(j);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  changed(job: Job) {
    if (job.ended) {
      // An event for a job that has been replaced already.
      if (this.#running.get(job.code) && this.#running.get(job.code)!.id !== job.id) return;
      this.#running.delete(job.code);
      if (job.message) this.failures.set(job.code, job.message);
      this.#update(job.code);
      if (job.message) ui.toast(`${job.code}: ${job.message.split("\n")[0]}`, "error");
      else if (job.installer && !job.stopped) ui.toast("Installer finished.");
    } else {
      const old = this.#running.get(job.code);
      const stopAt = job.stopped ? (old?.stopAt ?? Date.now()) : null;
      this.failures.delete(job.code);
      this.#running.set(job.code, { ...job, at: Date.now(), stopAt });
    }
    this.#now = Date.now();
    if (this.#running.size && !this.#timer) {
      this.#timer = setInterval(() => (this.#now = Date.now()), 1000);
    } else if (!this.#running.size) {
      clearInterval(this.#timer);
      this.#timer = undefined;
    }
  }

  get(code: string): Job | null {
    return this.#running.get(code) ?? null;
  }

  /** Seconds played so far. */
  elapsed(code: string): number {
    const j = this.#running.get(code);
    return j && !j.preparing ? j.playedS + Math.max(0, this.#now - j.at) / 1000 : 0;
  }

  canForce(code: string): boolean {
    const at = this.#running.get(code)?.stopAt;
    return !!at && this.#now - at >= FORCE_AFTER_MS;
  }

  async stop(job: Job, force = false) {
    try {
      await api.stopJob(job.id, force);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
}

export const jobs = new Jobs();
