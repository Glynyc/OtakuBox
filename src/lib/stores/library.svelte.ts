import { api, errorText } from "../api";
import type { AgeRating, NameFilters, NameKind, WorkSummary, WorkType } from "../types";
import { sortWorks } from "../sort";
import { emptyCounts } from "../worktype";
import { settings } from "./settings.svelte";
import { ui } from "./ui.svelte";

class Library {
  works = $state<WorkSummary[]>([]);
  /** Library totals per type, whatever the filter. */
  counts = $state(emptyCounts());
  total = $state(0);
  loaded = $state(false);
  /** The filter bar's choice; null = all types. */
  typeFilter = $state<WorkType | null>(null);
  /** Words to find in the titles, the code, the circle, the voice actors and the tags. */
  search = $state("");
  /** Keys of the circle, voice actors and tags to show; a work has to match every one. */
  circle = $state<string | null>(null);
  voiceActors = $state<string[]>([]);
  tags = $state<string[]>([]);
  ageRating = $state<AgeRating | null>(null);
  /** Only works in this collection, by its id. */
  collection = $state<number | null>(null);
  /** What the last list was filtered by, with the names to show. */
  filters = $state<NameFilters>({ circle: null, voiceActors: [], tags: [] });
  hasNameFilters = $derived(this.circle !== null || this.voiceActors.length > 0 || this.tags.length > 0);
  /** Only purchases without a folder. */
  ownedOnly = $state(false);
  ownedCount = $state(0);
  hasPurchases = $state(false);
  /** "Show them", for now: Play-only works are otherwise left out, except by the filter above. */
  showPlayOnly = $state(false);
  playOnlyCount = $derived(this.works.filter((w) => w.playOnly).length);
  hidingPlayOnly = $derived(!this.showPlayOnly && !this.ownedOnly);
  /** Purchase date means nothing without purchases. */
  sort = $derived(settings.sort === "bought" && !this.hasPurchases ? "added" : settings.sort);
  /** What the grid shows, in order. */
  shown = $derived(sortWorks(this.hidingPlayOnly ? this.works.filter((w) => !w.playOnly) : this.works, this.sort, settings.sortReversed, settings.titleLanguage));
  /** The last work whose data changed; `n` makes repeats count. */
  changed = $state<{ code: string; n: number }>({ code: "", n: 0 });
  /** The work open in the popup. */
  selectedId = $state<number | null>(null);
  #request = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  async refresh() {
    const request = ++this.#request;
    try {
      const list = await api.listWorks({
        workType: this.typeFilter,
        search: this.search,
        ownedNotInstalled: this.ownedOnly,
        circle: this.circle,
        voiceActors: this.voiceActors,
        tags: this.tags,
        ageRating: this.ageRating,
        collection: this.collection,
      });
      if (request !== this.#request) return; // a newer filter change is on its way
      this.works = list.works;
      this.counts = list.counts;
      this.total = list.total;
      this.ownedCount = list.ownedNotInstalled;
      this.hasPurchases = list.hasPurchases;
      this.filters = list.filters;
      this.loaded = true;
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  setTypeFilter(type: WorkType | null) {
    this.typeFilter = type;
    return this.refresh();
  }

  setOwnedOnly(on: boolean) {
    this.ownedOnly = on;
    return this.refresh();
  }

  setAgeRating(rating: AgeRating | null) {
    this.ageRating = rating;
    return this.refresh();
  }

  setCollection(id: number | null) {
    this.collection = id;
    return this.refresh();
  }

  /** Adds to the filters in use. A work has one circle, so a new one takes the old one's place. */
  addFilter(kind: NameKind, key: string) {
    if (kind === "circle") this.circle = key;
    else if (kind === "voiceActor") this.voiceActors = [...this.voiceActors.filter((k) => k !== key), key];
    else this.tags = [...this.tags.filter((k) => k !== key), key];
    return this.refresh();
  }

  removeFilter(kind: NameKind, key: string) {
    if (kind === "circle") this.circle = null;
    else if (kind === "voiceActor") this.voiceActors = this.voiceActors.filter((k) => k !== key);
    else this.tags = this.tags.filter((k) => k !== key);
    return this.refresh();
  }

  /** The circle, voice actors and tags; with `all`, the type, the age rating, the collection, the search and "Owned, not installed" too. */
  clearFilters(all = false) {
    this.#clear(all);
    return this.refresh();
  }

  /** Clears every filter and the search, and sets this one. */
  showOnly(kind: NameKind, key: string) {
    this.#clear(true);
    return this.addFilter(kind, key);
  }

  #clear(all: boolean) {
    this.circle = null;
    this.voiceActors = [];
    this.tags = [];
    if (all) {
      this.typeFilter = null;
      this.ageRating = null;
      this.collection = null;
      this.ownedOnly = false;
      this.search = "";
    }
  }

  /** Typing: waits for a short pause before asking. */
  setSearch(text: string) {
    this.search = text;
    this.#refreshSoon(120);
  }

  /** Fetched in the background, or edited in the popup. */
  workChanged(code: string) {
    this.changed = { code, n: this.changed.n + 1 };
    this.#refreshSoon(250);
  }

  #refreshSoon(ms: number) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.refresh(), ms);
  }

  open(id: number) {
    this.selectedId = id;
  }

  close() {
    this.selectedId = null;
  }
}

export const library = new Library();
