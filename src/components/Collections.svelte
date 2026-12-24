<!--
  The collections menu. In the popup (with `work`) it ticks the collections the work is in and
  makes new ones; in the filter bar it picks the one to show, and renames and deletes them.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { portal } from "../lib/portal";
  import { collections } from "../lib/stores/collections.svelte";
  import { library } from "../lib/stores/library.svelte";
  import type { WorkDetail } from "../lib/types";
  import ConfirmButton from "./ConfirmButton.svelte";
  import Icon from "./Icon.svelte";

  let { work = null }: { work?: WorkDetail | null } = $props();

  let button: HTMLButtonElement | undefined = $state();
  let menu: HTMLDivElement | undefined = $state();
  let open = $state(false);
  let newName = $state("");
  let busy = $state(false);
  /** The collection being renamed, and its new name. */
  let renaming = $state<{ id: number; name: string } | null>(null);

  const chosen = $derived(collections.items.find((c) => c.id === library.collection) ?? null);
  const mine = $derived(work ? collections.items.filter((c) => work.collections.includes(c.id)) : []);
  const label = $derived(work ? mine.map((c) => c.name).join(", ") || "Add to a collection" : (chosen?.name ?? "Collections"));

  async function show() {
    void collections.load(); // the counts change with the library
    open = true;
    await tick();
    menu?.querySelector<HTMLElement>("button, input")?.focus({ preventScroll: true });
  }
  function close(refocus = false) {
    open = false;
    renaming = null;
    newName = "";
    if (refocus) button?.focus();
  }
  function onkeydown(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    // Only the menu, not the popup behind it.
    e.preventDefault();
    e.stopPropagation();
    if (renaming) renaming = null;
    else close(true);
  }
  function onpointerdown(e: PointerEvent) {
    const at = e.target as Node;
    if (open && !menu?.contains(at) && !button?.contains(at)) close();
  }

  function pick(id: number | null) {
    close(true);
    void library.setCollection(id);
  }
  async function toggle(id: number, box: HTMLInputElement) {
    if (!work) return;
    const on = box.checked;
    if (!(await collections.put(id, work, on))) box.checked = !on;
  }
  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!work || busy || !newName.trim()) return;
    busy = true;
    if (await collections.create(newName, work)) newName = "";
    busy = false;
  }
  async function rename(e: SubmitEvent) {
    e.preventDefault();
    if (!renaming || busy) return;
    busy = true;
    if (await collections.rename(renaming.id, renaming.name)) renaming = null;
    busy = false;
  }
  const focus = (node: HTMLInputElement) => node.select();
  /** Out of the glass panels, below the button. Untracked: run again when the work reloads, it would
      take the menu out of the page for a moment, and the focus with it. */
  const float = (node: HTMLElement) => untrack(() => portal(node, { anchor: button, align: work ? "start" : "end" }).destroy);
</script>

<svelte:window onkeydowncapture={onkeydown} onpointerdowncapture={onpointerdown} />

<button
  bind:this={button}
  class={work ? "in-popup" : ["ctl", "in-bar", { active: chosen }]}
  aria-haspopup="dialog"
  aria-expanded={open}
  title={work ? "The collections this work is in" : "Show one collection"}
  data-testid={work ? "work-collections" : "collections-filter"}
  onclick={() => (open ? close() : show())}
>
  <span class="label">{label}</span>
  <Icon name="chevron" size={14} />
</button>

{#if open}
  <div class="menu" role="dialog" aria-label="Collections" tabindex="-1" data-testid="collections-menu" bind:this={menu} {@attach float}>
    {#if work}
      {#each collections.items as c (c.id)}
        <label class="row pick">
          <input type="checkbox" checked={work.collections.includes(c.id)} onchange={(e) => toggle(c.id, e.currentTarget)} />
          <span class="name">{c.name}</span>
        </label>
      {/each}
      <form class={["new", { first: !collections.items.length }]} onsubmit={create}>
        <input class="input" placeholder="New collection" aria-label="Name of the new collection" maxlength="100" bind:value={newName} data-testid="new-collection" />
        <button class="btn small" disabled={busy || !newName.trim()}>Create</button>
      </form>
    {:else if !collections.items.length}
      <p class="hint none">No collections yet. Open a work and use “Add to a collection”.</p>
    {:else}
      <button class={["row", "pick", { on: library.collection === null }]} aria-pressed={library.collection === null} onclick={() => pick(null)}>
        <span class="name">All works</span>
      </button>
      {#each collections.items as c (c.id)}
        {#if renaming?.id === c.id}
          <form class="row" onsubmit={rename}>
            <input class="input" aria-label="New name for {c.name}" maxlength="100" bind:value={renaming.name} {@attach focus} />
            <button class="btn small primary" disabled={busy || !renaming.name.trim()}>Save</button>
            <button type="button" class="btn small" onclick={() => (renaming = null)}>Cancel</button>
          </form>
        {:else}
          <div class="row">
            <button class={["pick", { on: library.collection === c.id }]} aria-pressed={library.collection === c.id} onclick={() => pick(c.id)}>
              <span class="name">{c.name}</span>
              <span class="count">{c.count}</span>
            </button>
            <button class="btn small" onclick={() => (renaming = { id: c.id, name: c.name })}>Rename</button>
            <ConfirmButton label="Delete" question="Delete? Its works stay in your library." danger onconfirm={() => collections.remove(c.id)} />
          </div>
        {/if}
      {/each}
    {/if}
  </div>
{/if}

<style>
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .in-bar {
    flex: none;
    max-width: 200px;
    border-radius: 999px;
    font-weight: 600;
  }
  .in-popup {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 260px;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-strong);
    font-size: 13px;
  }
  .in-popup:hover {
    color: var(--accent-strong);
  }
  .menu {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 260px;
    max-width: min(460px, calc(100vw - 16px));
    max-height: min(420px, calc(100vh - 16px));
    overflow-y: auto;
    padding: 8px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: var(--bg-deep);
    box-shadow: 0 18px 50px rgba(0, 0, 0, 0.5);
    color: var(--text);
  }
  .menu:focus {
    outline: none;
  }
  .row {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .row .input {
    flex: 1;
    width: 0;
    min-width: 140px;
  }
  .pick {
    display: flex;
    flex: 1;
    flex-wrap: nowrap;
    align-items: center;
    gap: 10px;
    min-width: 140px;
    min-height: 34px;
    padding: 0 10px;
    border: none;
    border-radius: 8px;
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .pick:hover {
    background: rgba(255, 255, 255, 0.06);
  }
  .pick.on {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-strong);
  }
  .pick input {
    flex: none;
    accent-color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .count {
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .new {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .new.first {
    margin-top: 0;
    padding-top: 0;
    border-top: none;
  }
  .none {
    margin: 6px;
    max-width: 240px;
  }
</style>
