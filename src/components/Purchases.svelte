<!-- Add works: the purchases that aren't in the library, to choose from. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { fetchTime, formatDate } from "../lib/format";
  import { openPlay } from "../lib/play";
  import { account } from "../lib/stores/account.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { localized } from "../lib/titles";
  import type { PurchaseItem } from "../lib/types";
  import { ageLabel, workTypeInfo } from "../lib/worktype";

  let { added }: { added: (works: number, what: string) => Promise<void> } = $props();

  let items = $state<PurchaseItem[]>([]);
  let on = $state<Record<string, boolean>>({});
  let busy = $state(false);

  const groups = $derived([
    { id: "play", name: "Play-only: open only in DLsite Play", items: items.filter((i) => !i.skipped && i.playOnly) },
    { id: "new", name: "Bought", items: items.filter((i) => !i.skipped && !i.playOnly) },
  ]);
  const fresh = $derived(items.filter((i) => !i.skipped));
  const skipped = $derived(items.filter((i) => i.skipped));
  const chosen = $derived(items.filter((i) => on[i.code]));

  async function load() {
    try {
      const list = await api.listPurchases();
      // Ticks survive a sync that runs meanwhile.
      on = Object.fromEntries(list.map((i) => [i.code, on[i.code] ?? !i.skipped]));
      items = list;
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
  $effect(() => {
    void account.status?.lastSync?.at;
    untrack(() => void load());
  });

  const name = (i: PurchaseItem) => (i.titleJa ? localized(i.titleJa, i.titleEn, settings.titleLanguage) : i.code);
  const tick = (list: PurchaseItem[], value: boolean) => list.forEach((i) => (on[i.code] = value));

  async function add() {
    busy = true;
    try {
      const n = await api.addPurchases(chosen.map((i) => i.code), fresh.filter((i) => !on[i.code]).map((i) => i.code));
      on = {};
      await load();
      if (n) await added(n, "");
      else ui.toast("Skipped. You can still add them later.");
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      busy = false;
    }
  }
</script>

{#snippet row(i: PurchaseItem)}
  <div class="item" data-testid="purchase">
    <input type="checkbox" bind:checked={on[i.code]} aria-label="Add {name(i)}" />
    <div class="what">
      <div>{name(i)}</div>
      <div class="sub">
        {#if i.titleJa}
          <span class="mono">{i.code}</span>
          {[localized(i.circle, i.circleEn, settings.titleLanguage), i.workType && workTypeInfo(i.workType).label, i.ageRating && ageLabel(i.ageRating)].filter(Boolean).join(" · ")}
        {:else}
          DLsite returned no details for this work.
        {/if}
      </div>
    </div>
    {#if i.playOnly}
      <span class="badge" data-testid="review-play-only">Play-only</span>
      <button class="btn small" onclick={() => openPlay(i.code)}>Open in DLsite Play</button>
    {/if}
    <span class="date">{formatDate(i.bought)}</span>
  </div>
{/snippet}

{#if items.length}
  <section class="card" data-testid="purchases">
    <h2>From your purchases</h2>
    {#if fresh.length}
      <div class="row">
        <button class="btn small" onclick={() => tick(fresh, true)}>All</button>
        <button class="btn small" onclick={() => tick(fresh, false)}>None</button>
        <span class="hint">Ones you leave out move to the skipped list.</span>
      </div>
    {:else}
      <p class="hint">Nothing new.</p>
    {/if}
    {#each groups as g (g.id)}
      {#if g.items.length}
        <h3>{g.name} ({g.items.length})</h3>
        {#each g.items as i (i.code)}{@render row(i)}{/each}
      {/if}
    {/each}
    {#if skipped.length}
      <details>
        <summary>Skipped before ({skipped.length})</summary>
        {#each skipped as i (i.code)}{@render row(i)}{/each}
      </details>
    {/if}
    <div class="row">
      <button class="btn primary" disabled={busy || (!chosen.length && !fresh.length)} onclick={add} data-testid="add-purchases">
        {chosen.length ? `Add ${chosen.length}` : "Skip all"}
      </button>
      {#if chosen.length}<span class="hint">Fetching their full details takes {fetchTime(chosen.length)}, in the background.</span>{/if}
    </div>
  </section>
{/if}

<style>
  .card {
    margin-bottom: 18px;
    padding: 20px 22px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  h2 {
    margin: 0 0 12px;
    color: var(--text-strong);
    font-size: 16px;
  }
  h3 {
    margin: 20px 0 8px;
    color: var(--text-strong);
    font-size: 13px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
    border-bottom: 1px solid var(--border);
  }
  .item input {
    accent-color: var(--accent);
  }
  .what {
    flex: 1;
    min-width: 0;
    word-break: break-word;
  }
  .sub,
  .date {
    color: var(--muted);
    font-size: 12px;
  }
  .date {
    white-space: nowrap;
  }
  .badge {
    padding: 3px 8px;
    border-radius: 999px;
    border: 1px solid rgba(143, 176, 219, 0.6);
    color: #b9d3f5;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
  details {
    margin-top: 18px;
    color: var(--text);
  }
  summary {
    color: var(--muted);
    font-size: 13px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
  }
</style>
