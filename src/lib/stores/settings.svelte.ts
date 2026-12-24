import { api, errorText } from "../api";
import { SORTS } from "../sort";
import type { SettingKey, Settings, SortKey } from "../types";
import { ui } from "./ui.svelte";

export const TILE_MIN = 180;
export const TILE_MAX = 360;
export const TILE_DEFAULT = 240;

class SettingsStore {
  titleLanguage = $state<Settings["titleLanguage"]>("en");
  blurAdultCovers = $state(false);
  tileSize = $state(TILE_DEFAULT);
  hideMediaInfo = $state(true);
  sort = $state<SortKey>("added");
  sortReversed = $state(false);

  async load() {
    try {
      const s = await api.getSettings();
      this.titleLanguage = s.titleLanguage === "ja" ? "ja" : "en";
      this.blurAdultCovers = !!s.blurAdultCovers;
      this.hideMediaInfo = s.hideMediaInfo !== false;
      if (SORTS.some((x) => x.key === s.sort)) this.sort = s.sort;
      this.sortReversed = !!s.sortReversed;
      const tile = Number(s.tileSize);
      if (tile >= TILE_MIN && tile <= TILE_MAX) this.tileSize = tile;
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  setTitleLanguage(lang: Settings["titleLanguage"]) {
    this.titleLanguage = lang;
    this.#save("titleLanguage", lang);
  }

  setBlurAdultCovers(on: boolean) {
    this.blurAdultCovers = on;
    this.#save("blurAdultCovers", on);
  }

  setHideMediaInfo(on: boolean) {
    this.hideMediaInfo = on;
    this.#save("hideMediaInfo", on);
  }

  /** A new order starts in its usual direction. */
  setSort(key: SortKey) {
    this.sort = key;
    this.#save("sort", key);
    this.setSortReversed(false);
  }

  setSortReversed(on: boolean) {
    this.sortReversed = on;
    this.#save("sortReversed", on);
  }

  /** `save` is false while the slider is being dragged. */
  setTileSize(px: number, save: boolean) {
    this.tileSize = Math.min(TILE_MAX, Math.max(TILE_MIN, Math.round(px)));
    if (save) this.#save("tileSize", this.tileSize);
  }

  #save<K extends SettingKey>(key: K, value: Settings[K]) {
    api.setSetting(key, value).catch((e) => ui.toast(errorText(e), "error"));
  }
}

export const settings = new SettingsStore();
