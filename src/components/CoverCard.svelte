<script lang="ts">
  import { settings } from "../lib/stores/settings.svelte";
  import { displayTitle, localized } from "../lib/titles";
  import type { WorkSummary } from "../lib/types";
  import { ageLabel, workTypeInfo } from "../lib/worktype";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let { work, onopen }: { work: WorkSummary; onopen: () => void } = $props();
  const title = $derived(displayTitle(work, settings.titleLanguage));
  /** Without any details the type is unknown, so its badge says why instead. */
  const label = $derived(
    work.fromPurchases ? workTypeInfo(work.workType).label : { ok: workTypeInfo(work.workType).label, pending: "Not fetched yet", unavailable: "Unavailable", failed: "Fetch failed" }[work.fetchState],
  );
</script>

<button class="card" onclick={onopen} title={title} data-testid="work-card">
  <div class={["cover", { uninstalled: work.installCount === 0 && !work.playOnly }]}>
    <Cover {title} image={work.cover} ageRating={work.ageRating} />
    <span class="badges">
      <span class="badge">{label}</span>
      {#if work.finished}<span class="badge done" title="Finished" data-testid="finished-badge"><Icon name="check" size={12} /></span>{/if}
      {#if work.playOnly}<span class="badge play" title="Only opens in DLsite Play" data-testid="play-only-badge">Play-only</span>
      {:else if work.installCount === 0}<span class="badge">Not installed</span>{/if}
    </span>
    {#if work.ageRating && work.ageRating !== "all"}
      <span class={["badge", "age", { r18: work.ageRating === "r18" }]}>{ageLabel(work.ageRating)}</span>
    {/if}
  </div>
  <div class="meta">
    <div class="title">{title}</div>
    <div class="sub">{localized(work.circle, work.circleEn, settings.titleLanguage) || work.code}</div>
  </div>
</button>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    /* The hovered card paints above every other card, also while it settles back (the delay
       is the lift's duration). WebKitGTK composites the lifting cover, and any card painted
       after it was composited with it for the length of the animation and redrawn a pixel
       wider and taller: the card below wobbled (found in Choumai). */
    position: relative;
    z-index: 0;
    transition: z-index 0s 0.2s;
  }
  .card:hover,
  .card:focus-visible {
    z-index: 1;
    transition-delay: 0s;
  }
  .cover {
    position: relative;
    /* DLsite's main image shape. */
    aspect-ratio: 4 / 3;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    overflow: hidden;
    background: var(--surface);
    transition:
      transform 0.2s ease,
      box-shadow 0.2s ease,
      border-color 0.2s ease;
  }
  /* Stacks with the R-18 blur (see Cover.svelte). Hover never unblurs. */
  .cover.uninstalled {
    --cover-dim: saturate(0.35) brightness(0.75);
  }
  .badges {
    position: absolute;
    left: 8px;
    top: 8px;
    right: 8px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .badge {
    padding: 3px 8px;
    border-radius: 999px;
    background: rgba(20, 26, 39, 0.8);
    border: 1px solid var(--border-strong);
    color: var(--text);
    font-size: 11px;
    font-weight: 600;
  }
  .badge.done {
    display: inline-flex;
    align-items: center;
    color: #a9dcb5;
  }
  .badge.play {
    border-color: rgba(143, 176, 219, 0.6);
    color: #b9d3f5;
  }
  .badge.age {
    position: absolute;
    right: 8px;
    bottom: 8px;
  }
  .badge.age.r18 {
    border-color: rgba(240, 140, 150, 0.6);
    color: #ffb3bb;
  }
  .card:hover .cover,
  .card:focus-visible .cover {
    transform: translateY(-4px);
    border-color: rgba(143, 176, 219, 0.45);
    box-shadow: var(--glow);
  }
  .card:focus-visible {
    outline: none;
  }
  .meta {
    padding: 0 2px;
    min-width: 0;
  }
  .title {
    color: var(--text-strong);
    font-weight: 600;
    /* Fixed, so Japanese and Latin titles give rows of the same height. */
    line-height: 20px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    margin-top: 2px;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
