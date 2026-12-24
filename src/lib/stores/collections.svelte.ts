import { api, errorText } from "../api";
import type { Collection } from "../types";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

/** The user's collections, by name. */
class Collections {
  items = $state<Collection[]>([]);

  async load() {
    try {
      this.items = await api.listCollections();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  /** Runs a change, then reads the list again. False: it failed, and the user was told why. */
  async #change(f: () => Promise<unknown>): Promise<boolean> {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
      return false;
    }
    await this.load();
    return true;
  }

  /** Makes a collection with this work in it. */
  async create(name: string, work: { id: number; code: string }) {
    const ok = await this.#change(() => api.createCollection(name, work.id));
    if (ok) library.workChanged(work.code);
    return ok;
  }

  rename(id: number, name: string) {
    return this.#change(() => api.renameCollection(id, name));
  }

  /** Its works stay in the library. */
  async remove(id: number) {
    const ok = await this.#change(() => api.deleteCollection(id));
    if (ok && library.collection === id) await library.setCollection(null);
    return ok;
  }

  async put(id: number, work: { id: number; code: string }, on: boolean) {
    const ok = await this.#change(() => api.putInCollection(id, work.id, on));
    if (ok) library.workChanged(work.code);
    return ok;
  }
}

export const collections = new Collections();
