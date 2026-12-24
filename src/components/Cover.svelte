<!--
  A work's cover. Falls back to a generated cover when there's no cached file or it won't
  load, never a broken-image icon. R-18 covers are blurred when the setting is on.
-->
<script lang="ts">
  import { coverBlur } from "../lib/blur";
  import { coverFor } from "../lib/covers";
  import { imageSrc } from "../lib/media";
  import { settings } from "../lib/stores/settings.svelte";
  import type { AgeRating, ImageRef } from "../lib/types";

  let {
    title,
    image,
    ageRating,
    lazy = true,
    revealed = false,
    onreveal,
  }: {
    title: string;
    image: ImageRef | null;
    ageRating: AgeRating | null;
    lazy?: boolean;
    /** Shown unblurred on request (the popup's "Show image"). */
    revealed?: boolean;
    /** Offers a Show/Hide image toggle on a blurred cover (never inside buttons like grid cards). */
    onreveal?: () => void;
  } = $props();

  let loadFailed = $state(false);
  /** Portrait and square covers (books) are shown whole instead of cropped to 4:3. */
  let whole = $state(false);
  $effect(() => {
    image?.localPath;
    loadFailed = false;
    whole = false;
  });

  const src = $derived((loadFailed ? null : imageSrc(image)) ?? coverFor(title));
  /** Why it's blurred, whether or not it's currently revealed. */
  const reason = $derived(coverBlur(ageRating, settings.blurAdultCovers, !!image && !loadFailed));
  const blurred = $derived(!!reason && !revealed);
</script>

<!-- The frame clips the blur (edges never bleed) and, when blurred, is its own compositing
     layer, so neighbouring cards' hover lift/glow can't repaint it mid-animation. -->
<span class={["cover-frame", { layer: blurred, whole }]}>
  <img
    class={["cover-img", { blurred }]}
    {src}
    alt=""
    loading={lazy ? "lazy" : "eager"}
    draggable="false"
    onload={(e) => {
      const { naturalWidth: w, naturalHeight: h } = e.currentTarget as HTMLImageElement;
      whole = h > 0 && w / h < 1.15;
    }}
    onerror={() => (loadFailed = true)}
  />
</span>
{#if reason && onreveal}
  <button class="reveal" onclick={onreveal} title={ageRating ? "Cover of an R-18 work" : "The age rating of this work is unknown"}>
    {revealed ? "Hide image" : "Show image"}
  </button>
{/if}

<style>
  /* Blur and the parent's dimming (--cover-dim, "Not installed") are two variables in one
     filter, so they stack instead of one overriding the other. Both unset → no filter. */
  .cover-frame {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: inherit;
  }
  /* Own layer for blurred covers: promoted once, so hover animations elsewhere don't
     re-rasterise the blur (in WebKitGTK that showed as a dark edge flashing for a frame). */
  .cover-frame.layer {
    transform: translateZ(0);
    will-change: transform;
    backface-visibility: hidden;
    isolation: isolate;
  }
  .cover-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: var(--cover-blur,) var(--cover-dim,);
  }
  .whole {
    background: var(--bg-deep);
  }
  .whole .cover-img {
    object-fit: contain;
  }
  /* Scaled up inside the clipping frame so the blur's soft, darkened edges fall outside it. */
  .blurred {
    --cover-blur: blur(18px) brightness(0.8);
    transform: scale(1.18);
  }
  .reveal {
    position: absolute;
    left: 50%;
    bottom: 8px;
    transform: translateX(-50%);
    padding: 3px 9px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: rgba(20, 26, 39, 0.85);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
</style>
