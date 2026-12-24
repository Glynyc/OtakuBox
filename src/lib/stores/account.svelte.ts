import { api, errorText } from "../api";
import type { AccountStatus } from "../types";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

/** The optional DLsite login. */
class Account {
  status = $state<AccountStatus | null>(null);
  #listening = false;

  async start() {
    if (!this.#listening) {
      this.#listening = true;
      api.onAccountChanged((s) => this.#changed(s));
    }
    await this.#run(async () => void (this.status = await api.accountStatus()));
  }

  logIn = () => this.#run(() => api.logIn());
  checkLogin = () => this.#run(() => api.checkLogin());
  logOut = () => this.#run(() => api.logOut());
  sync = () => this.#run(() => api.syncPurchases());

  #changed(s: AccountStatus) {
    const before = this.status;
    this.status = s;
    if (!before?.running || s.running) return;
    if (s.message) return ui.toast(s.message, "error");
    if (!s.lastSync || s.lastSync.at === before.lastSync?.at) return; // stopped
    void library.refresh(); // owned works, and details for blocked ones
    const lost = s.lastSync.lostPlayOnly.length;
    if (lost) ui.toast(`${lost} work${lost === 1 ? " is" : "s are"} no longer marked Play-only. See Settings.`, "error");
    ui.toast(s.lastSync.new ? `${s.lastSync.new} new purchase${s.lastSync.new === 1 ? "" : "s"}. Choose what to add in Add works.` : "No new purchases.");
  }

  async #run(f: () => Promise<void>) {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
}

export const account = new Account();
