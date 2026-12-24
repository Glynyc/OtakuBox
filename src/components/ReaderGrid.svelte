<!-- The reader's thumbnails. They load as they scroll into view. -->
<script lang="ts">
  import type { Direction, PageInfo } from "../lib/types";

  let {
    pages,
    current,
    direction,
    blurred,
    src,
    onpick,
  }: {
    pages: PageInfo[];
    current: number;
    direction: Direction;
    blurred: boolean;
    src: (page: number) => string;
    onpick: (page: number) => void;
  } = $props();

  const ratio = (p: PageInfo) => (p.size ? `${p.size[0]} / ${p.size[1]}` : "3 / 4");
  /** Starts at the current page. */
  const here = (n: number) => (node: HTMLElement) => {
    if (n === current) {
      node.scrollIntoView({ block: "center" });
      node.focus({ preventScroll: true });
    }
  };
</script>

<div class="grid" dir={direction} data-testid="reader-grid">
  {#each pages as p, n (n)}
    <button class={["thumb", { on: n === current }]} onclick={() => onpick(n)} title={p.name} aria-label={`Page ${n + 1}`} {@attach here(n)}>
      <span class="pic"><img class={{ blurred }} style:aspect-ratio={ratio(p)} src={src(n)} alt="" loading="lazy" decoding="async" /></span>
      <span class="n">{n + 1}</span>
    </button>
  {/each}
</div>

<style>
  .grid {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    align-content: start;
    gap: 14px;
    padding: 72px 28px 76px;
    overflow-y: auto;
    background: rgba(10, 14, 22, 0.97);
  }
  .thumb {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 8px;
    border: 1px solid transparent;
    border-radius: 10px;
    background: none;
    color: var(--muted);
  }
  .thumb:hover {
    background: rgba(255, 255, 255, 0.06);
  }
  .thumb.on {
    border-color: var(--accent-strong);
    background: rgba(111, 139, 179, 0.25);
    color: var(--text-strong);
  }
  .pic {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 180px;
    overflow: hidden;
  }
  img {
    max-width: 100%;
    max-height: 180px;
    min-width: 60px;
    object-fit: contain;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.06);
  }
  img.blurred {
    filter: blur(14px);
  }
  .n {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
</style>
