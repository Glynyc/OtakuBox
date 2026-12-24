<!--
  The reader. It covers the whole window, and hides the library and the popup behind it so their
  blur layers cost nothing. Only a few decoded pages are kept (lib/reader.ts `wanted`), as bitmaps
  the reader closes itself: WebKitGTK doesn't give back an <img>'s memory if it's dropped soon
  after it was shown (measured: 5 GB after a minute of quick turns).
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { api, errorText } from "../lib/api";
  import { coverBlur } from "../lib/blur";
  import { boxes, clampZoom, onScreen, pageAt, pageInOther, spreadOf, spreads, tops, toward, USUAL, viewFor, wanted, zone, type Size } from "../lib/reader";
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { displayTitle } from "../lib/titles";
  import type { BookInfo, PageInfo, View, WorkDetail } from "../lib/types";
  import ReaderBar from "./ReaderBar.svelte";
  import ReaderGrid from "./ReaderGrid.svelte";

  let { work, book, start, onclose }: { work: WorkDetail; book: BookInfo; start: number; onclose: () => void } = $props();

  // One reader per opening: these are only starting values.
  let at = $state(untrack(() => book.version));
  let page = $state(untrack(() => start));
  // An untyped work opens here because its files look like a manga.
  let view = $state<View>(untrack(() => viewFor(work.workType === "cg" ? "cg" : "manga", book.view)));
  let finished = $state(untrack(() => !!book.finishedAt));

  const version = $derived(book.versions[at]);
  let infos = $state.raw<PageInfo[]>([]);
  let loadError = $state("");
  const sizes = $derived(infos.map((i): Size => i.size ?? USUAL));
  const scrolling = $derived(view.layout === "scroll");
  const list = $derived(spreads(sizes, view.layout, view.coverOffset));
  const current = $derived(spreadOf(list, page));

  let root: HTMLDivElement;
  let stage: HTMLDivElement;
  let vw = $state(0);
  let vh = $state(0);
  let grid = $state(false);
  let ended = $state(false);
  let full = $state(false);
  let bars = $state(true);
  /** The pointer is at an edge, so the bars show for as long as it stays. */
  let peek = $state(false);
  let reveal = $state(false);
  const blurred = $derived(!!coverBlur(work.ageRating, settings.blurAdultCovers) && !reveal);

  // ── Pictures ──
  /** `bitmap` is the decoded page, and `canvas` shows it at the size it has on screen. */
  interface Picture {
    el: HTMLCanvasElement | HTMLImageElement;
    bitmap: ImageBitmap | null;
    ready: Promise<void>;
  }
  const pictures = new Map<number, Picture>();
  const problems = new SvelteMap<number, string>();
  /** Another version was opened: answers for the old one no longer count. */
  let opening = 0;
  let gone = false;

  function picture(n: number): Picture {
    const have = pictures.get(n);
    if (have) return have;
    const [mine, v] = [opening, version.n];
    const img = new Image();
    // A canvas would show only a GIF's first frame.
    const moves = /\.gif$/i.test(infos[n].name);
    const made: Picture = { el: moves ? img : document.createElement("canvas"), bitmap: null, ready: Promise.resolve() };
    const load = async () => {
      try {
        await new Promise((done, failed) => {
          [img.onload, img.onerror] = [done, failed];
          img.src = api.pageImage(book.installId, book.revision, v, n);
        });
        if (moves || pictures.get(n) !== made) return;
        const bitmap = await createImageBitmap(img);
        if (pictures.get(n) !== made) return bitmap.close(); // dropped meanwhile
        made.bitmap = bitmap;
        draw(made);
      } catch {
        if (pictures.get(n) !== made) return;
        const why = await api.pageProblem(book.installId, book.revision, v, n).catch(errorText);
        if (mine === opening) problems.set(n, why);
      } finally {
        if (!moves) img.removeAttribute("src");
      }
    };
    pictures.set(n, made);
    made.ready = load();
    return made;
  }

  /** Draws a page at its size on screen, but never larger than it is. Not on screen: nothing. */
  function draw({ el, bitmap }: Picture) {
    if (!bitmap || !(el instanceof HTMLCanvasElement) || !el.parentElement) return;
    const part = Math.min(1, (el.parentElement.clientWidth * devicePixelRatio) / bitmap.width);
    const [w, h] = [Math.max(1, Math.round(bitmap.width * part)), Math.max(1, Math.round(bitmap.height * part))];
    if (el.width === w && el.height === h && el.dataset.drawn) return;
    [el.width, el.height] = [w, h];
    const c = el.getContext("2d");
    if (!c) return;
    c.imageSmoothingQuality = "high";
    c.drawImage(bitmap, 0, 0, w, h);
    el.dataset.drawn = "1";
  }

  function wipe(el: Picture["el"]) {
    if (!(el instanceof HTMLCanvasElement)) return;
    el.width = el.height = 0;
    delete el.dataset.drawn;
  }

  function drop(keep: readonly number[]) {
    for (const [n, { el, bitmap }] of pictures) {
      if (keep.includes(n)) continue;
      pictures.delete(n);
      el.remove();
      bitmap?.close();
      wipe(el);
      if (el instanceof HTMLImageElement) el.removeAttribute("src");
    }
  }

  const mount = (n: number) => (node: HTMLElement) =>
    untrack(() => {
      const p = picture(n);
      node.prepend(p.el);
      draw(p);
      return () => {
        // Unless it's already in the other layout.
        if (!p.el.parentElement || p.el.parentElement === node) wipe(p.el);
      };
    });

  let round = 0;
  /** Loads pages ahead one at a time, once the page just turned to has been painted. */
  async function preload() {
    const mine = ++round;
    const near = wanted(list, [current], sizes);
    drop(near);
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 30)));
    for (const n of near) {
      if (gone || mine !== round || settling || scrolling) return;
      await picture(n).ready;
    }
  }

  async function openVersion() {
    const mine = ++opening;
    drop([]);
    problems.clear();
    [infos, shown, loadError] = [[], [], ""];
    try {
      const got = await api.pageSizes(book.installId, book.revision, version.n);
      if (mine !== opening) return;
      page = Math.min(page, got.length - 1);
      anchor = { page, part: 0 };
      infos = got;
    } catch (e) {
      if (mine === opening) loadError = errorText(e);
    }
  }

  // ── One or two pages ──
  /** What's on screen. It follows `current` once those pages are decoded, so turning never flashes. */
  let shown = $state.raw<number[]>([]);
  let landing: "start" | "end" = "start";
  let settling = false;
  const same = (a: readonly number[] | undefined, b: readonly number[]) => a?.join() === b.join();

  async function settle() {
    if (settling) return;
    settling = true;
    round++;
    while (!gone && !scrolling && list.length && !same(list[current], shown)) {
      const [mine, target] = [opening, list[current]];
      drop([...wanted(list, [current], sizes), ...shown]);
      await Promise.all(target.map((n) => picture(n).ready));
      if (gone || mine !== opening) continue;
      shown = target;
      await tick();
      const end = landing === "end";
      stage.scrollTop = end ? stage.scrollHeight : 0;
      stage.scrollLeft = (view.direction === "rtl") !== end ? stage.scrollWidth : 0;
      landing = "start";
    }
    settling = false;
    if (!gone && !scrolling && list.length) void preload();
  }
  $effect(() => {
    void [list, current, scrolling];
    untrack(() => void settle());
  });

  const sheet = $derived(onScreen(shown, view.direction));
  const sheetBoxes = $derived(sheet.length && sheet.every((n) => sizes[n]) ? boxes(sheet.map((n) => sizes[n]), view.fit, view.zoom, [vw, vh], devicePixelRatio) : []);

  // After a new size (zoom, window, fit) the pages are stretched at once and redrawn when it settles.
  let redraw: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void [sheetBoxes, strip];
    clearTimeout(redraw);
    redraw = setTimeout(() => pictures.forEach(draw), 120);
  });

  // ── Vertical scroll ──
  let y = $state(0);
  /** Where the user is, however the pages are sized. */
  let anchor = { page: 0, part: 0 };
  const strip = $derived(scrolling ? sizes.map((s) => boxes([s], view.fit, view.zoom, [vw, vh], devicePixelRatio)[0]) : []);
  const starts = $derived(tops(strip.map((b) => b[1])));
  const total = $derived(starts[starts.length - 1]);
  const stripWidth = $derived(strip.reduce((w, b) => Math.max(w, b[0]), vw));
  const visible = $derived.by(() => {
    if (!scrolling || !strip.length || !vh) return [];
    const [first, last] = [pageAt(starts, y), pageAt(starts, y + vh - 1)];
    return wanted(list, Array.from({ length: last - first + 1 }, (_, i) => first + i), sizes);
  });
  $effect(() => {
    if (!scrolling) return;
    void starts;
    untrack(() => {
      stage.scrollTop = starts[anchor.page] + anchor.part * (strip[anchor.page]?.[1] ?? 0);
      stage.scrollLeft = (stripWidth - vw) / 2;
      y = stage.scrollTop;
    });
  });
  $effect(() => {
    const keep = visible;
    if (scrolling) untrack(() => drop(keep));
  });

  function onscroll() {
    if (!scrolling || !strip.length) return;
    y = stage.scrollTop;
    const n = pageAt(starts, y);
    anchor = { page: n, part: (y - starts[n]) / (strip[n][1] || 1) };
    page = y + vh >= total - 2 ? strip.length - 1 : pageAt(starts, y + vh / 3);
  }

  // ── Moving ──
  function go(n: number) {
    ended = false;
    page = Math.min(infos.length - 1, Math.max(0, n));
    if (!scrolling) return;
    anchor = { page, part: 0 };
    stage.scrollTop = starts[page];
  }

  function turn(by: 1 | -1, land: "start" | "end" = "start") {
    if (!infos.length) return;
    if (ended) {
      if (by < 0) ended = false;
      return;
    }
    if (scrolling) {
      if (by > 0 && atEdge("down")) ended = true;
      else go(by < 0 && y > starts[anchor.page] + 2 ? anchor.page : anchor.page + by);
      return;
    }
    const next = list[current + by];
    landing = land;
    if (next) page = next[0];
    else if (by > 0) ended = true;
    bars = false;
  }

  const atEdge = (d: "up" | "down") => (d === "up" ? stage.scrollTop <= 1 : stage.scrollTop + stage.clientHeight >= stage.scrollHeight - 2);

  /** Scrolls as far as there is something to see; then turns. */
  function scrollOrTurn(d: "up" | "down", part: number) {
    if (!ended && !atEdge(d)) stage.scrollBy(0, (d === "down" ? 1 : -1) * vh * part);
    else turn(d === "down" ? 1 : -1, d === "down" ? "start" : "end");
  }

  function sideways(side: "left" | "right") {
    const room = side === "left" ? stage.scrollLeft > 1 : stage.scrollLeft + stage.clientWidth < stage.scrollWidth - 2;
    if (room && !ended) stage.scrollBy((side === "left" ? -1 : 1) * vw * 0.8, 0);
    else turn(toward(side, view.direction));
  }

  /** Zooms around a point of the window; null: back to 1. */
  async function zoom(by: number | null, x = vw / 2, top = vh / 2) {
    const measure = () => {
      const [w, h] = scrolling ? [stripWidth, total] : [sheetBoxes.reduce((n, b) => n + b[0], 0), Math.max(0, ...sheetBoxes.map((b) => b[1]))];
      return { w, h, left: Math.max(0, (vw - w) / 2), top: Math.max(0, (vh - h) / 2) };
    };
    const before = measure();
    const point = [(stage.scrollLeft + x - before.left) / before.w, (stage.scrollTop + top - before.top) / before.h];
    view.zoom = by === null ? 1 : clampZoom(view.zoom * by);
    await tick();
    const after = measure();
    stage.scrollLeft = point[0] * after.w + after.left - x;
    stage.scrollTop = point[1] * after.h + after.top - top;
  }

  function change(part: Partial<View>) {
    if (part.layout) anchor = { page, part: 0 };
    Object.assign(view, part);
  }

  function pickVersion(n: number) {
    const other = book.versions[n];
    flush();
    page = pageInOther(page, version.pages, other);
    at = n;
    ended = false;
    void openVersion();
    api.chooseBookVersion(book.installId, book.revision, other.n).catch(complain);
  }

  // ── Remembering ──
  const complain = (e: unknown) => ui.toast(errorText(e), "error");
  /** Just marked as finished: next time starts at the beginning. */
  let done = false;
  const waiting = new Map<string, { timer: ReturnType<typeof setTimeout>; save: () => Promise<void> }>();
  function later(key: string, save: () => Promise<void>) {
    clearTimeout(waiting.get(key)?.timer);
    const timer = setTimeout(() => {
      waiting.delete(key);
      save().catch(complain);
    }, 400);
    waiting.set(key, { timer, save });
  }
  function flush() {
    for (const { timer, save } of waiting.values()) {
      clearTimeout(timer);
      save().catch(complain);
    }
    waiting.clear();
  }
  $effect(() => {
    if (!infos.length) return;
    const [v, n] = [version.n, page];
    done = false;
    later("page", () => api.savePage(book.installId, book.revision, v, done ? 0 : n));
  });
  let first = true;
  $effect(() => {
    const v = $state.snapshot(view);
    if (!first) later("view", () => api.saveView(work.id, v));
    first = false;
  });

  async function finish() {
    try {
      await api.setFinished(work.id, true);
      finished = done = true;
      await api.savePage(book.installId, book.revision, version.n, 0);
      library.workChanged(work.code);
    } catch (e) {
      complain(e);
    }
  }

  // ── Input ──
  function fullscreen(on: boolean) {
    full = on;
    api.setFullscreen(on).catch(complain);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.altKey || e.metaKey) return;
    const from = e.target instanceof HTMLElement ? e.target : null;
    const button = !!from?.closest("button") && (e.key === " " || e.key === "Enter");
    if (e.key !== "Escape" && (button || from?.tagName === "SELECT" || e.key === "Tab")) return;
    const zooms: Record<string, () => void> = { "+": () => void zoom(1.25), "=": () => void zoom(1.25), "-": () => void zoom(0.8), "0": () => void zoom(null) };
    const always: Record<string, () => void> = {
      Escape: () => (grid ? (grid = false) : ended ? (ended = false) : full ? fullscreen(false) : onclose()),
      f: () => fullscreen(!full),
      F11: () => fullscreen(!full),
      g: () => (grid = !grid),
    };
    const reading: Record<string, () => void> = {
      ArrowLeft: () => sideways("left"),
      ArrowRight: () => sideways("right"),
      ArrowUp: () => scrollOrTurn("up", 0.25),
      ArrowDown: () => scrollOrTurn("down", 0.25),
      " ": () => scrollOrTurn(e.shiftKey ? "up" : "down", 0.9),
      PageDown: () => (scrolling ? scrollOrTurn("down", 0.9) : turn(1)),
      PageUp: () => (scrolling ? scrollOrTurn("up", 0.9) : turn(-1)),
      Home: () => go(0),
      End: () => go(infos.length - 1),
      ...zooms,
    };
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    const act = e.ctrlKey ? zooms[key] : (always[key] ?? (grid ? undefined : reading[key]));
    if (!act) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.repeat && ["f", "F11", "g", "Escape"].includes(key)) return;
    act();
  }

  let pushed = 0;
  let lastWheel = 0;
  let lastTurn = 0;
  function onwheel(e: WheelEvent) {
    if (e.ctrlKey) {
      e.preventDefault();
      void zoom(Math.exp(-Math.sign(e.deltaY) * Math.min(0.2, Math.abs(e.deltaY) / 400)), e.clientX, e.clientY);
      return;
    }
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY) || !e.deltaY) return;
    const d = e.deltaY > 0 ? "down" : "up";
    const [now, pause] = [performance.now(), performance.now() - lastWheel];
    lastWheel = now;
    const room = stage.scrollHeight > stage.clientHeight + 2;
    if (!ended && !atEdge(d)) {
      pushed = 0;
      return; // the page scrolls
    }
    e.preventDefault();
    // Reaching the edge stops there: turning takes a new push. A touchpad sends many small steps.
    if (room && pushed === 0 && pause < 200) return;
    if (pause > 400 || Math.sign(pushed) !== Math.sign(e.deltaY)) pushed = 0;
    pushed += e.deltaY;
    if (Math.abs(pushed) < 40 || now - lastTurn < 120) return;
    [pushed, lastTurn] = [0, now];
    turn(d === "down" ? 1 : -1, d === "down" ? "start" : "end");
  }

  let drag: { x: number; y: number; left: number; top: number; moved: boolean } | null = $state(null);
  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    stage.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, left: stage.scrollLeft, top: stage.scrollTop, moved: false };
  }
  function onpointermove(e: PointerEvent) {
    peek = e.clientY < 60 || e.clientY > vh - 60;
    if (!drag) return;
    const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
    if (Math.hypot(dx, dy) > 5) drag.moved = true;
    if (drag.moved) stage.scrollTo(drag.left - dx, drag.top - dy);
  }
  function onpointerup(e: PointerEvent) {
    const was = drag;
    drag = null;
    if (!was || was.moved) return;
    const side = zone(e.clientX, vw);
    if (side === "middle") bars = !bars;
    else turn(toward(side, view.direction));
  }

  const label = $derived.by(() => {
    if (!infos.length) return "";
    const s = scrolling ? [page] : list[current];
    return `${s[0] + 1}${s.length > 1 ? `–${s[1] + 1}` : ""} of ${infos.length}`;
  });
  const title = $derived(displayTitle(work, settings.titleLanguage));

  onMount(() => {
    const before = document.activeElement as HTMLElement | null;
    document.documentElement.classList.add("reading");
    root.focus();
    void openVersion();
    // Not passive, so it can keep the page from zooming.
    stage.addEventListener("wheel", onwheel, { passive: false });
    return () => {
      gone = true;
      opening++;
      flush();
      clearTimeout(redraw);
      drop([]);
      if (full) void api.setFullscreen(false);
      document.documentElement.classList.remove("reading");
      before?.focus();
    };
  });
</script>

<svelte:window onkeydowncapture={onkeydown} />

<div class="reader" role="dialog" aria-modal="true" aria-label={title} tabindex="-1" bind:this={root} bind:clientWidth={vw} bind:clientHeight={vh} data-testid="reader">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class={["stage", { blurred, dragging: drag?.moved }]} bind:this={stage} {onscroll} {onpointerdown} {onpointermove} {onpointerup} onpointercancel={() => (drag = null)}>
    {#if scrolling}
      <div class="strip" style:width={`${stripWidth}px`} style:height={`${total}px`}>
        {#each visible as n (n)}
          <div class="page" style:top={`${starts[n]}px`} style:left={`${(stripWidth - strip[n][0]) / 2}px`} style:width={`${strip[n][0]}px`} style:height={`${strip[n][1]}px`} data-page={n} {@attach mount(n)}>
            {#if problems.has(n)}{@render problem(n)}{/if}
          </div>
        {/each}
      </div>
    {:else}
      <div class="sheet">
        {#each sheet as n, i (n)}
          <div class="page" style:width={`${sheetBoxes[i]?.[0] ?? 0}px`} style:height={`${sheetBoxes[i]?.[1] ?? 0}px`} data-page={n} {@attach mount(n)}>
            {#if problems.has(n)}{@render problem(n)}{/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>

  {#if loadError}
    <div class="card" data-testid="reader-error"><p>{loadError}</p><button class="btn" onclick={onclose}>Close</button></div>
  {:else if !infos.length || (!scrolling && !shown.length)}
    <p class="wait">Opening…</p>
  {:else if ended}
    <div class="card" data-testid="reader-end">
      <strong>The end</strong>
      {#if finished}<p>Finished.</p>{:else}<button class="btn primary" onclick={finish} data-testid="finish">Mark as finished</button>{/if}
      <button class="btn" onclick={() => go(0)}>Read again</button>
      <button class="btn" onclick={onclose}>Close</button>
    </div>
  {:else if blurred}
    <button class="btn show" onclick={() => (reveal = true)}>Show pages</button>
  {/if}

  {#if grid}
    <ReaderGrid
      pages={infos}
      current={page}
      direction={view.direction}
      {blurred}
      src={(n) => api.pageImage(book.installId, book.revision, version.n, n, true)}
      onpick={(n) => {
        go(n);
        grid = false;
      }}
    />
  {/if}
  {#if bars || peek || grid}
    <ReaderBar
      {title}
      versions={book.versions}
      version={at}
      {view}
      {page}
      count={version.pages}
      {label}
      {grid}
      {full}
      onversion={pickVersion}
      onview={change}
      onzoom={(by) => void zoom(by)}
      onpage={go}
      ongrid={() => (grid = !grid)}
      onfull={() => fullscreen(!full)}
      {onclose}
    />
  {/if}
</div>

{#snippet problem(n: number)}
  <div class="problem" data-testid="page-problem"><strong>Page {n + 1}</strong>{problems.get(n)}</div>
{/snippet}

<style>
  :global(:root.reading :is(.app, [data-portal-root], [data-player-bar])) {
    visibility: hidden;
  }
  .reader {
    position: fixed;
    inset: 0;
    z-index: 500;
    overflow: hidden;
    background: #0a0e16;
    outline: none;
    user-select: none;
  }
  /* No scroll bars: they'd change the window's size, and with it the fit. */
  .stage {
    position: absolute;
    inset: 0;
    overflow: auto;
    scrollbar-width: none;
    touch-action: none;
  }
  .stage::-webkit-scrollbar {
    display: none;
  }
  .stage.dragging {
    cursor: grabbing;
  }
  .sheet {
    display: flex;
    align-items: center;
    justify-content: center;
    width: max-content;
    min-width: 100%;
    min-height: 100%;
  }
  .strip {
    position: relative;
  }
  .page {
    position: relative;
    flex: none;
  }
  .strip .page {
    position: absolute;
  }
  .page :global(:is(img, canvas)) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .blurred .page :global(:is(img, canvas)) {
    filter: blur(40px);
  }
  .problem {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px;
    border: 1px solid var(--border-strong);
    background: var(--bg-deep);
    line-height: 1.5;
    text-align: center;
  }
  .wait,
  .show {
    position: absolute;
    left: 50%;
    top: 50%;
    z-index: 1;
    margin: 0;
    transform: translate(-50%, -50%);
  }
  .show {
    border-color: var(--border-strong);
    background: var(--bg-deep);
    color: var(--text-strong);
  }
  .wait {
    color: var(--muted);
    pointer-events: none;
  }
  .card {
    position: absolute;
    left: 50%;
    top: 50%;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 280px;
    padding: 22px;
    transform: translate(-50%, -50%);
    border: 1px solid var(--border-strong);
    border-radius: 14px;
    background: rgba(20, 26, 39, 0.97);
    text-align: center;
  }
  .card strong {
    color: var(--text-strong);
    font-size: 17px;
  }
  .card p {
    margin: 0;
  }
</style>
