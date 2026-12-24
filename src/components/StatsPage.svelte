<!-- Numbers about the library, all counted locally (src-tauri/src/db/stats.rs). -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { nameId, playtime } from "../lib/format";
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { displayTitle, localized } from "../lib/titles";
  import type { NameKind, NameStat, Stats, TimeStat } from "../lib/types";
  import { ageLabel, WORK_TYPES } from "../lib/worktype";

  let stats = $state<Stats | null>(null);
  let error = $state("");
  let request = 0;

  async function load() {
    const mine = ++request;
    try {
      const s = await api.stats();
      if (mine === request) [stats, error] = [s, ""];
    } catch (e) {
      if (mine === request) error = errorText(e);
    }
  }
  // Again after a work changed, and when the popup closes: it may have been played or removed.
  $effect(() => {
    void [library.changed, library.selectedId];
    untrack(() => void load());
  });

  const lang = $derived(settings.titleLanguage);
  const types = $derived(stats ? WORK_TYPES.map((t) => ({ label: t.label, n: stats!.types[t.type] })) : []);
  const ages = $derived(
    stats
      ? [
          ...(["all", "r15", "r18"] as const).map((a) => ({ label: ageLabel(a), n: stats!.ages[a] })),
          ...(stats.ages.unknown ? [{ label: "Unknown", n: stats.ages.unknown }] : []),
        ]
      : [],
  );
  const time = (s: number) => (s > 0 ? playtime(s) : "—");

  /** Nothing but this one, so the library shows what was counted. */
  function show(kind: NameKind, key: string) {
    ui.page = "library";
    void library.showOnly(kind, key);
  }
</script>

{#snippet tile(label: string, n: number)}
  <div class="tile"><b>{n}</b><span>{label}</span></div>
{/snippet}

{#snippet bars(rows: { label: string; n: number }[], total: number)}
  <div class="bars">
    {#each rows as r (r.label)}
      <span>{r.label}</span>
      <span class="track"><span class="bar" style:width="{total ? (r.n / total) * 100 : 0}%"></span></span>
      <span class="n">{r.n}</span>
    {/each}
  </div>
{/snippet}

{#snippet times(title: string, id: string, t: TimeStat, none: string)}
  <section class="card" data-testid={id}>
    <h2>{title}</h2>
    {#if t.totalS > 0}
      <p class="big">{playtime(t.totalS)}</p>
      {#if t.removedS > 0}<p class="hint">Includes {playtime(t.removedS)} from works no longer in your library.</p>{/if}
      <ol>
        {#each t.top as w (w.work.id)}
          <li>
            <button class="name" onclick={() => library.open(w.work.id)}>{displayTitle(w.work, lang)}</button>
            <span class="n">{playtime(w.seconds)}</span>
          </li>
        {/each}
      </ol>
    {:else}
      <p class="hint">{none}</p>
    {/if}
  </section>
{/snippet}

{#snippet names(title: string, one: string, kind: NameKind, all: { count: number; top: NameStat[] })}
  <section class="card" data-testid="stats-{kind}">
    <h2>{title}{#if all.count > all.top.length}<small>{all.top.length} of {all.count}</small>{/if}</h2>
    {#if kind === "voiceActor" && all.count}
      <p class="hint note">A work with several voice actors counts in full for each of them, its time too. So these numbers can add up to more than the totals above.</p>
    {/if}
    {#if all.count}
      <table>
        <thead><tr><th>{one}</th><th>Works</th><th>Playtime</th><th>Listening time</th></tr></thead>
        <tbody>
          {#each all.top as s (s.key)}
            <tr>
              <td>
                <button class="name" title="Show only these works" onclick={() => show(kind, s.key)}>{localized(s.ja, s.en, lang)}</button>
                {#if s.shared}<span class="id mono" title="Another one has the same name">{nameId(s.key)}</span>{/if}
              </td>
              <td class="n">{s.works}</td>
              <td class="n">{time(s.playedS)}</td>
              <td class="n">{time(s.listenedS)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {:else}
      <p class="hint">None known yet.</p>
    {/if}
  </section>
{/snippet}

<div class="page" data-testid="stats">
  <h1>Stats</h1>
  {#if error}<p class="error-box">{error}</p>{/if}
  {#if stats}
    <div class="tiles">
      {@render tile("Works", stats.total)}
      {@render tile("Installed", stats.installed)}
      {#if library.hasPurchases}{@render tile("Owned, not installed", stats.ownedNotInstalled)}{/if}
      {@render tile("Finished reading", stats.finished)}
    </div>
    {#if stats.playOnly}
      <p class="hint" data-testid="stats-play-only">
        All numbers here include {stats.playOnly} Play-only work{stats.playOnly === 1 ? "" : "s"}. The library hides {stats.playOnly === 1 ? "it" : "them"} until you choose to show {stats.playOnly === 1 ? "it" : "them"}.
      </p>
    {/if}
    <div class="two">
      <section class="card"><h2>Types</h2>{@render bars(types, stats.total)}</section>
      <section class="card"><h2>Age ratings</h2>{@render bars(ages, stats.total)}</section>
      {@render times("Playtime", "stats-played", stats.played, "Nothing played yet.")}
      {@render times("Listening time", "stats-listened", stats.listened, "Nothing listened to yet.")}
    </div>
    {@render names("Top circles", "Circle", "circle", stats.circles)}
    {@render names("Top voice actors", "Voice actor", "voiceActor", stats.voiceActors)}
  {:else if !error}
    <p class="hint">Counting…</p>
  {/if}
</div>

<style>
  .page {
    max-width: 1060px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 20px;
    color: var(--text-strong);
    font-size: 26px;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 18px;
    margin-bottom: 18px;
  }
  .tile,
  .card {
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 16px 22px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .tile b,
  .big {
    color: var(--text-strong);
    font-size: 26px;
    font-weight: 700;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr));
    gap: 18px;
    margin: 18px 0;
  }
  .card {
    min-width: 0;
    padding: 20px 22px;
  }
  .card + .card {
    margin-top: 18px;
  }
  .two .card {
    margin-top: 0;
  }
  h2 {
    margin: 0 0 12px;
    color: var(--text-strong);
    font-size: 16px;
  }
  small {
    margin-left: 10px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
  }
  .hint {
    margin: 0;
  }
  .note {
    margin-bottom: 12px;
  }
  .big {
    margin: 0 0 4px;
  }
  .bars {
    display: grid;
    grid-template-columns: max-content 1fr max-content;
    align-items: center;
    gap: 10px 14px;
  }
  .track {
    height: 8px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.06);
  }
  .bar {
    display: block;
    height: 100%;
    border-radius: 4px;
    background: var(--accent);
  }
  .n {
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }
  ol {
    margin: 12px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 5px 0;
  }
  .name {
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    color: var(--text);
    text-align: left;
    overflow-wrap: anywhere;
  }
  li .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name:hover {
    color: var(--accent-strong);
    text-decoration: underline;
  }
  .id {
    margin-left: 8px;
    color: var(--muted);
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    padding: 0 0 8px 20px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    text-align: right;
    white-space: nowrap;
  }
  td {
    padding: 6px 0 6px 20px;
    border-top: 1px solid var(--border);
  }
  th:first-child,
  td:first-child {
    width: 100%;
    padding-left: 0;
    text-align: left;
  }
</style>
