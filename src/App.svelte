<script lang="ts">
  import { onMount, untrack } from "svelte";
  import AddWorks from "./components/AddWorks.svelte";
  import CoverGrid from "./components/CoverGrid.svelte";
  import FilterBar from "./components/FilterBar.svelte";
  import Reader from "./components/Reader.svelte";
  import PlayerBar from "./components/PlayerBar.svelte";
  import SettingsPage from "./components/SettingsPage.svelte";
  import StatsPage from "./components/StatsPage.svelte";
  import Toasts from "./components/Toasts.svelte";
  import TopBar from "./components/TopBar.svelte";
  import WorkModal from "./components/WorkModal.svelte";
  import { api } from "./lib/api";
  import { account } from "./lib/stores/account.svelte";
  import { collections } from "./lib/stores/collections.svelte";
  import { fetcher } from "./lib/stores/fetch.svelte";
  import { jobs } from "./lib/stores/jobs.svelte";
  import { library } from "./lib/stores/library.svelte";
  import { player } from "./lib/stores/player.svelte";
  import { reader } from "./lib/stores/reader.svelte";
  import { settings } from "./lib/stores/settings.svelte";
  import { ui } from "./lib/stores/ui.svelte";
  import { SORTS } from "./lib/sort";
  import type { AgeRating } from "./lib/types";
  import { isWorkType, workTypeInfo } from "./lib/worktype";

  let main: HTMLElement | undefined = $state();
  $effect(() => {
    ui.page;
    main?.scrollTo(0, 0); // each page starts at the top
  });

  // The page and the popup end above the player bar.
  $effect(() => {
    document.documentElement.style.setProperty("--player-height", player.now ? "84px" : "0px");
  });

  // A game ended, sound started or stopped, or the reader closed: new times, also in the grid's
  // order and in Stats.
  $effect(() => {
    const { code } = jobs.updated;
    if (code) untrack(() => library.workChanged(code));
  });
  // Derived, because `player.now` itself changes with every tick of the clock.
  const heard = $derived(player.now?.code);
  const hearing = $derived(!!player.now?.playing);
  $effect(() => {
    const code = heard;
    void hearing;
    if (code) return () => untrack(() => library.workChanged(code));
  });
  $effect(() => {
    const code = reader.open?.work.code;
    if (code) return () => untrack(() => library.workChanged(code));
  });

  onMount(async () => {
    // Dev only, for screenshots: `?type=<work type>`, `?open=<work id>`, `?settings`, `?stats`, `?add`,
    // `?search=<words>`, `?circle=`, `?va=`, `?tag=` (names), `?age=<all|r15|r18>`, `?collection=<id>`, `?sort=<key>`, `?reversed`, `?blur`, `?owned`, and with `?open`: `&listen` for the track list, `&read` for the reader.
    const params = import.meta.env.DEV ? new URLSearchParams(location.search) : new URLSearchParams();
    const type = params.get("type");
    if (isWorkType(type)) library.typeFilter = type;
    library.search = params.get("search") ?? "";
    library.circle = params.get("circle");
    library.voiceActors = params.getAll("va");
    library.tags = params.getAll("tag");
    const age = params.get("age");
    if (age === "all" || age === "r15" || age === "r18") library.ageRating = age as AgeRating;
    if (params.get("collection")) library.collection = Number(params.get("collection"));
    await settings.load(); // the order first, so the grid doesn't jump
    // Not saved, like the blur below.
    const sort = SORTS.find((s) => s.key === params.get("sort"));
    if (sort) [settings.sort, settings.sortReversed] = [sort.key, params.has("reversed")];
    await Promise.all([collections.load(), library.refresh(), fetcher.start(), jobs.start(), player.start(), account.start()]);
    if (params.get("open")) {
      if (params.has("listen")) player.showTracks(Number(params.get("open")));
      else library.open(Number(params.get("open")));
      if (params.has("read")) {
        const work = await api.getWork(Number(params.get("open")));
        const book = await api.bookInfo(work.installs[0].id);
        if (book.versions.length) reader.show(work, book, book.versions[book.version].resume ?? 0);
      }
    }
    if (params.has("owned")) await library.setOwnedOnly(true);
    if (params.has("add")) ui.page = "add";
    if (params.has("stats")) ui.page = "stats";
    if (params.has("settings")) ui.page = "settings";
    // Blur on for this page load only (not saved).
    if (params.has("blur")) settings.blurAdultCovers = true;
  });
</script>

<div class="app" inert={library.selectedId !== null}>
  <TopBar />
  <main bind:this={main}>
    {#if ui.page === "settings"}
      <SettingsPage />
    {:else if ui.page === "stats"}
      <StatsPage />
    {:else if ui.page === "add"}
      <AddWorks />
    {:else}
      <FilterBar />
      <div class="content">
        {#if !library.loaded}
          <div class="empty">Loading your library…</div>
        {:else if library.total === 0}
          <div class="empty">
            <h2>Your library is empty</h2>
            <p>Scan the folder you keep your DLsite works in, or add works by product code.</p>
            <button class="btn primary" onclick={() => (ui.page = "add")}>Add works</button>
          </div>
        {:else if library.shown.length === 0 && library.works.length > 0}
          <div class="empty">Only Play-only works here, and they're hidden.</div>
        {:else if library.works.length === 0 && (library.hasNameFilters || library.ageRating !== null || library.collection !== null)}
          <div class="empty" data-testid="no-match">
            <p>No works match these filters.</p>
            <button class="btn" onclick={() => library.clearFilters(true)}>Clear all filters</button>
          </div>
        {:else if library.works.length === 0 && library.ownedOnly}
          <div class="empty">No works you own are waiting to be installed{library.typeFilter || library.search.trim() ? " with these filters" : ""}.</div>
        {:else if library.works.length === 0}
          <div class="empty">
            No {library.typeFilter ? workTypeInfo(library.typeFilter).label : ""} works
            {library.search.trim() ? `with “${library.search.trim()}” in the title.` : "in your library."}
          </div>
        {:else}
          <CoverGrid />
        {/if}
      </div>
    {/if}
  </main>
</div>

{#if library.selectedId !== null}
  <WorkModal workId={library.selectedId} onclose={() => library.close()} />
{/if}

<PlayerBar />
{#if reader.open}
  <Reader work={reader.open.work} book={reader.open.book} start={reader.open.page} onclose={() => reader.close()} />
{/if}
<Toasts />

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: calc(100% - var(--player-height, 0px));
  }
  main {
    flex: 1;
    overflow-y: auto;
  }
  .content {
    padding: 4px 28px 40px;
  }
  .empty {
    padding: 80px 0;
    text-align: center;
    color: var(--muted);
  }
  .empty h2 {
    margin: 0 0 8px;
    color: var(--text-strong);
    font-size: 20px;
  }
</style>
