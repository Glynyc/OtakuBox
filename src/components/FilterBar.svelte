<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import { settings, TILE_MAX, TILE_MIN } from "../lib/stores/settings.svelte";
  import { nameId } from "../lib/format";
  import { directionLabel, SORTS } from "../lib/sort";
  import { localized } from "../lib/titles";
  import type { AgeRating, NameKind, NameLabel, SortKey, WorkType } from "../lib/types";
  import { ageLabel, WORK_TYPES } from "../lib/worktype";
  import Collections from "./Collections.svelte";
  import Icon from "./Icon.svelte";

  const filters: { type: WorkType | null; label: string }[] = [
    { type: null, label: "All" },
    ...WORK_TYPES.map((t) => ({ type: t.type, label: t.label })),
  ];
  let searchBox: HTMLInputElement | undefined = $state();

  function onkeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f" && library.selectedId === null) {
      e.preventDefault();
      searchBox?.focus();
      searchBox?.select();
    }
  }
  function clear() {
    library.setSearch("");
    searchBox?.focus();
  }

  const count = (type: WorkType | null) => (type ? library.counts[type] : library.total);

  const sorts = $derived(SORTS.filter((s) => s.key !== "bought" || library.hasPurchases));
  const direction = $derived(directionLabel(library.sort, settings.sortReversed));

  const ages: AgeRating[] = ["all", "r15", "r18"];
  /** The circle, voice actors and tags the list is filtered by. */
  const chips = $derived<{ kind: NameKind; word: string; label: NameLabel }[]>(
    library.hasNameFilters
      ? [
          ...(library.filters.circle ? [{ kind: "circle" as const, word: "Circle", label: library.filters.circle }] : []),
          ...library.filters.voiceActors.map((label) => ({ kind: "voiceActor" as const, word: "Voice actor", label })),
          ...library.filters.tags.map((label) => ({ kind: "tag" as const, word: "Tag", label })),
        ]
      : [],
  );
</script>

<svelte:window {onkeydown} />

<div class="bar">
  <div class="types" role="group" aria-label="Work type">
    {#each filters as f (f.type ?? "all")}
      <button
        class={["ctl", { active: library.typeFilter === f.type }]}
        aria-pressed={library.typeFilter === f.type}
        data-testid="type-{f.type ?? 'all'}"
        onclick={() => library.setTypeFilter(f.type)}
      >
        {f.label}
        <span class="count">{count(f.type)}</span>
      </button>
    {/each}
    {#if library.hasPurchases}
      <button
        class={["ctl", "owned", { active: library.ownedOnly }]}
        aria-pressed={library.ownedOnly}
        data-testid="owned-filter"
        title="Works you bought that have no folder here"
        onclick={() => library.setOwnedOnly(!library.ownedOnly)}
      >
        Owned, not installed
        <span class="count">{library.ownedCount}</span>
      </button>
    {/if}
  </div>

  <select
    class={["ctl", "age", { active: library.ageRating !== null }]}
    aria-label="Age rating"
    title="Age rating"
    data-testid="age-filter"
    value={library.ageRating ?? ""}
    onchange={(e) => library.setAgeRating((e.currentTarget.value || null) as AgeRating | null)}
  >
    <option value="">Any rating</option>
    {#each ages as a (a)}<option value={a}>{ageLabel(a)}</option>{/each}
  </select>

  <Collections />

  <div class="sort" role="group" aria-label="Sort">
    <select class="ctl" aria-label="Sort by" title="Sort by" data-testid="sort" value={library.sort} onchange={(e) => settings.setSort(e.currentTarget.value as SortKey)}>
      {#each sorts as s (s.key)}<option value={s.key}>{s.label}</option>{/each}
    </select>
    <button class="ctl" title="Reverse the order" aria-label="{direction}. Reverse the order" data-testid="sort-direction" onclick={() => settings.setSortReversed(!settings.sortReversed)}>
      {direction}
    </button>
  </div>

  <div class="search">
    <Icon name="search" size={15} />
    <input
      bind:this={searchBox}
      type="text"
      placeholder="Search"
      aria-label="Search titles, circles, voice actors, tags and product codes"
      title="Titles, circles, voice actors, tags and product codes, in Japanese or English (Ctrl+F)"
      spellcheck="false"
      data-testid="search"
      value={library.search}
      oninput={(e) => library.setSearch(e.currentTarget.value)}
      onkeydown={(e) => e.key === "Escape" && clear()}
    />
    {#if library.search}
      <button class="clear" onclick={clear} aria-label="Clear the search"><Icon name="close" size={14} /></button>
    {/if}
  </div>

  <label class="tile" title="Tile size">
    <Icon name="grid" size={12} />
    <input
      type="range"
      min={TILE_MIN}
      max={TILE_MAX}
      step="4"
      value={settings.tileSize}
      aria-label="Tile size"
      oninput={(e) => settings.setTileSize(Number(e.currentTarget.value), false)}
      onchange={(e) => settings.setTileSize(Number(e.currentTarget.value), true)}
    />
    <Icon name="grid" size={18} />
  </label>
</div>

{#if chips.length}
  <div class="chosen" role="group" aria-label="Filters" data-testid="name-filters">
    {#each chips as c (c.kind + c.label.key)}
      <span class="chip">
        <span class="word">{c.word}</span>
        {localized(c.label.ja, c.label.en, settings.titleLanguage)}
        {#if c.label.shared}<span class="word mono" title="Another one has the same name" data-testid="chip-id">{nameId(c.label.key)}</span>{/if}
        <button class="remove" aria-label="Remove this filter" onclick={() => library.removeFilter(c.kind, c.label.key)}><Icon name="close" size={12} /></button>
      </span>
    {/each}
    {#if chips.length > 1}
      <button class="link" onclick={() => library.clearFilters()}>Clear these</button>
    {/if}
  </div>
{/if}

{#if library.playOnlyCount > 0 && !library.ownedOnly}
  <p class="note" data-testid="play-only-note">
    {#if library.hidingPlayOnly}
      {library.playOnlyCount} Play-only work{library.playOnlyCount === 1 ? "" : "s"} hidden ·
      <button class="link" onclick={() => (library.showPlayOnly = true)}>Show {library.playOnlyCount === 1 ? "it" : "them"}</button>
    {:else}
      Showing Play-only works for now ·
      <button class="link" onclick={() => (library.showPlayOnly = false)}>Hide them again</button>
    {/if}
  </p>
{/if}

<style>
  .chosen {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 0 28px 14px;
    font-size: 12.5px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--accent);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-strong);
  }
  .word {
    color: var(--muted);
  }
  .remove {
    display: grid;
    padding: 2px;
    border: none;
    border-radius: 999px;
    background: none;
    color: var(--muted);
  }
  .remove:hover {
    color: var(--text-strong);
  }
  .age {
    border-radius: 999px;
    font-weight: 600;
  }
  .sort {
    display: flex;
    flex: none;
  }
  .sort .ctl {
    font-weight: 600;
    white-space: nowrap;
  }
  .sort select {
    border-radius: 999px 0 0 999px;
  }
  .sort button {
    margin-left: -1px;
    border-radius: 0 999px 999px 0;
    color: var(--muted);
    font-size: 12.5px;
  }
  .sort option,
  .age option {
    background: var(--bg-deep);
    color: var(--text);
  }
  .note {
    margin: 0;
    padding: 0 28px 14px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font: inherit;
    text-decoration: underline;
  }
  .owned {
    margin-left: 10px;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 16px;
    padding: 18px 28px 16px;
  }
  .types {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    flex: 1 1 380px;
  }
  .ctl {
    border-radius: 999px;
    padding: 0 14px;
    font-weight: 600;
    white-space: nowrap;
  }
  .count {
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .ctl.active .count {
    color: var(--text-strong);
    opacity: 0.8;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 230px;
    height: 34px;
    padding: 0 10px 0 12px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.45);
    color: var(--muted);
  }
  .search:focus-within {
    border-color: var(--accent);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: none;
    color: var(--text);
  }
  .clear {
    display: grid;
    padding: 2px;
    border: none;
    background: none;
    color: var(--muted);
  }
  .clear:hover {
    color: var(--text-strong);
  }
  .tile {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .tile input {
    width: 96px;
    accent-color: var(--accent);
  }
</style>
