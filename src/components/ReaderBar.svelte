<!-- The reader's bars: what's open and how it's shown on top, the page slider below. -->
<script lang="ts">
  import type { BookVersion, Fit, Layout, View } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    title,
    versions,
    version,
    view,
    page,
    count,
    label,
    grid,
    full,
    onversion,
    onview,
    onzoom,
    onpage,
    ongrid,
    onfull,
    onclose,
  }: {
    title: string;
    versions: BookVersion[];
    version: number;
    view: View;
    page: number;
    count: number;
    /** e.g. "3–4 of 42" */
    label: string;
    grid: boolean;
    full: boolean;
    onversion: (n: number) => void;
    onview: (change: Partial<View>) => void;
    /** Times this; null: back to 1. */
    onzoom: (by: number | null) => void;
    onpage: (page: number) => void;
    ongrid: () => void;
    onfull: () => void;
    onclose: () => void;
  } = $props();

  const LAYOUTS = [
    { id: "single", icon: "single", name: "One page" },
    { id: "double", icon: "double", name: "Two pages" },
    { id: "scroll", icon: "scroll", name: "Vertical scroll" },
  ] as const satisfies { id: Layout; icon: string; name: string }[];
  const FITS: { id: Fit; name: string }[] = [
    { id: "height", name: "Fit height" },
    { id: "width", name: "Fit width" },
    { id: "original", name: "Original size" },
  ];
  const rtl = $derived(view.direction === "rtl");

  /** After a click the keys go back to turning pages. */
  function letGo(e: MouseEvent) {
    if (e.detail > 0 && e.target instanceof Element && e.target.closest("button")) (document.activeElement as HTMLElement | null)?.blur();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="bar top" onclick={letGo} data-testid="reader-bar">
  <button class="icon-btn" onclick={onclose} title="Close (Esc)" aria-label="Close the reader"><Icon name="close" size={20} /></button>
  <div class="title">{title}</div>
  {#if versions.length > 1}
    <select class="input version" aria-label="Version" value={version} onchange={(e) => (onversion(Number(e.currentTarget.value)), e.currentTarget.blur())} data-testid="reader-version">
      {#each versions as v, i (v.n)}<option value={i}>{v.name} ({v.format})</option>{/each}
    </select>
  {/if}
  <div class="group" role="radiogroup" aria-label="Layout">
    {#each LAYOUTS as l (l.id)}
      <button class={["icon-btn", { on: view.layout === l.id }]} role="radio" aria-checked={view.layout === l.id} aria-label={l.name} title={l.name} onclick={() => onview({ layout: l.id })}>
        <Icon name={l.icon} />
      </button>
    {/each}
  </div>
  {#if view.layout === "double"}
    <button class={["btn", "small", { on: view.coverOffset }]} aria-pressed={view.coverOffset} title="Show the first page alone, so the pairs match the printed book" onclick={() => onview({ coverOffset: !view.coverOffset })} data-testid="cover-offset">
      Cover alone
    </button>
  {/if}
  <button class="btn small" title="Reading direction" onclick={() => onview({ direction: rtl ? "ltr" : "rtl" })} data-testid="direction">
    {rtl ? "← Right to left" : "Left to right →"}
  </button>
  <select class="input fit" aria-label="Fit" value={view.fit} onchange={(e) => (onview({ fit: e.currentTarget.value as Fit, zoom: 1 }), e.currentTarget.blur())}>
    {#each FITS as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
  </select>
  <div class="group">
    <button class="icon-btn" onclick={() => onzoom(1 / 1.25)} aria-label="Zoom out" title="Zoom out (−)"><Icon name="minus" /></button>
    <button class="zoom" onclick={() => onzoom(null)} title="Reset the zoom (0)" data-testid="zoom">{Math.round(view.zoom * 100)}%</button>
    <button class="icon-btn" onclick={() => onzoom(1.25)} aria-label="Zoom in" title="Zoom in (+)"><Icon name="plus" /></button>
  </div>
  <button class={["icon-btn", { on: grid }]} onclick={ongrid} aria-label="Thumbnails" title="Thumbnails (G)"><Icon name="grid" /></button>
  <button class={["icon-btn", { on: full }]} onclick={onfull} aria-label="Fullscreen" title="Fullscreen (F)"><Icon name="expand" /></button>
</div>

<div class="bar bottom">
  <input
    type="range"
    dir={rtl ? "rtl" : "ltr"}
    min="0"
    max={Math.max(0, count - 1)}
    value={page}
    disabled={count < 2}
    aria-label="Page"
    oninput={(e) => onpage(Number(e.currentTarget.value))}
    onchange={(e) => e.currentTarget.blur()}
    data-testid="reader-slider"
  />
  <span class="count" data-testid="reader-count">{label}</span>
</div>

<style>
  .bar {
    position: absolute;
    left: 0;
    right: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    background: rgba(20, 26, 39, 0.94);
  }
  .top {
    top: 0;
    border-bottom: 1px solid var(--border);
  }
  .bottom {
    bottom: 0;
    gap: 16px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
  .title {
    flex: 1;
    min-width: 60px;
    overflow: hidden;
    color: var(--text-strong);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  select {
    width: auto;
    min-height: 32px;
    padding: 4px 8px;
    font-size: 13px;
  }
  .version {
    max-width: 240px;
  }
  .group {
    display: flex;
    align-items: center;
  }
  .on {
    background: rgba(111, 139, 179, 0.35);
    color: var(--text-strong);
  }
  .zoom {
    min-width: 52px;
    border: none;
    background: none;
    font-variant-numeric: tabular-nums;
  }
  input[type="range"] {
    flex: 1;
    accent-color: var(--accent-strong);
  }
  .count {
    min-width: 90px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
</style>
