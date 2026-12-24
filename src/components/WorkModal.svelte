<script lang="ts">
  import { untrack } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { api, errorText } from "../lib/api";
  import { dlsiteUrl } from "../lib/codes";
  import { coverFor } from "../lib/covers";
  import { formatDate } from "../lib/format";
  import { imageSrc } from "../lib/media";
  import { fetcher } from "../lib/stores/fetch.svelte";
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { displayTitle, localized, secondaryTitle } from "../lib/titles";
  import { player } from "../lib/stores/player.svelte";
  import type { AudioInfo, BookInfo, ListMode, WorkDetail } from "../lib/types";
  import { ageLabel, workTypeInfo } from "../lib/worktype";
  import Collections from "./Collections.svelte";
  import Cover from "./Cover.svelte";
  import CustomWork from "./CustomWork.svelte";
  import Icon from "./Icon.svelte";
  import ListenView from "./ListenView.svelte";
  import { panelFor } from "../lib/listen";
  import { reader } from "../lib/stores/reader.svelte";
  import OpenPanel from "./OpenPanel.svelte";
  import TypeSuggestion from "./TypeSuggestion.svelte";
  import TextFiles from "./TextFiles.svelte";
  import WorkInfo from "./WorkInfo.svelte";

  let { workId, onclose }: { workId: number; onclose: () => void } = $props();

  let work = $state<WorkDetail | null>(null);
  let loadError = $state("");
  /** "Show image" on a blurred cover, for this work only. */
  let revealCover = $state(false);
  const reduceMotion = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  // The overlay is the portal root for floating menus (see lib/portal.ts), so the focus trap
  // covers it rather than just the dialog.
  let overlay: HTMLDivElement | undefined = $state();
  let closeBtn: HTMLButtonElement | undefined = $state();

  const title = $derived(work ? displayTitle(work, settings.titleLanguage) : "");
  const second = $derived(work ? secondaryTitle(work, settings.titleLanguage) : null);
  // The backdrop is heavily blurred anyway, so it uses the cover even when the R-18 blur is on.
  const backdrop = $derived(imageSrc(work?.cover) ?? coverFor(title));

  $effect(() => {
    const id = workId;
    work = null;
    loadError = "";
    revealCover = false;
    api
      .getWork(id)
      .then((w) => {
        if (id === workId) work = w;
      })
      .catch((e) => (loadError = errorText(e)));
  });

  // Fetched or edited while open: load it again, keeping what's shown until then.
  $effect(() => {
    const { code } = library.changed;
    untrack(() => {
      if (work && work.code === code) void reload();
    });
  });

  async function reload() {
    const id = workId;
    try {
      const w = await api.getWork(id);
      if (id === workId) work = w;
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  // ── What the work's folder holds, to listen to and to suggest details from ──
  let pickedInstall = $state<number | null>(null);
  let audio = $state<AudioInfo | null>(null);
  /** The track list is open, and what a click on a video does. */
  let list = $state<ListMode | null>(null);
  /** The texts and PDFs are open. */
  let texts = $state(false);
  let book = $state<BookInfo | null>(null);
  /** Counts version picks: an answer asked for before one is out of date. */
  let picks = 0;
  const available = $derived(work?.installs.filter((i) => !i.missing) ?? []);
  const installId = $derived(
    (available.find((i) => i.id === (pickedInstall ?? work?.lastInstallId)) ?? available[0])?.id ?? null,
  );

  async function loadAudio() {
    const [id, before] = [installId, picks];
    if (id === null) return void (audio = null);
    try {
      const a = await api.audioInfo(id);
      if (id === installId && before === picks) audio = a;
    } catch (e) {
      if (id === installId) ui.toast(errorText(e), "error");
    }
  }

  /** Pages are only looked for where they matter: archives have to be opened for it. */
  const mayRead = $derived(!!work && (work.workType === "manga" || work.workType === "cg" || !work.typeKnown));
  async function loadBook() {
    const [id, before] = [installId, picks];
    if (id === null || !mayRead) return void (book = null);
    try {
      const b = await api.bookInfo(id);
      if (id === installId && before === picks) book = b;
    } catch (e) {
      if (id === installId) ui.toast(errorText(e), "error");
    }
  }
  const look = async () => void (await Promise.all([loadAudio(), loadBook()]));

  async function chooseBook(version: number) {
    if (!book) return;
    picks++;
    book = { ...book, version };
    try {
      await api.chooseBookVersion(book.installId, book.revision, book.versions[version].n);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
    await loadBook();
  }

  /** What the files look like; a ZIP of pictures only shows once it's opened. */
  const guess = $derived(audio?.guess ?? (book?.versions.length ? "manga" : null));
  const readable = $derived(!audio || !book || !!(book.versions.length || book.problems.length || audio.pdfs.length));
  const panel = $derived(work ? panelFor(work, guess, readable) : "other");

  /** Shows the version everywhere at once, and saves it whether or not anything is played. */
  async function chooseVersion(version: number) {
    if (!audio) return;
    picks++;
    audio = { ...audio, version };
    try {
      await api.chooseVersion(audio.installId, audio.revision, version);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
    await loadAudio();
  }
  $effect(() => {
    void [installId, mayRead];
    untrack(() => {
      [audio, book] = [null, null];
      void look();
    });
  });
  $effect(() => {
    workId;
    untrack(() => {
      pickedInstall = null;
      list = null;
      texts = false;
    });
  });
  // Back from the reader: a new page to continue from, or finished.
  $effect(() => {
    if (reader.open) return;
    untrack(() => {
      if (book) void loadBook();
    });
  });
  // Opened from the player bar: straight to the tracks, also when the popup is already open.
  $effect(() => {
    if (player.tracksOf !== workId) return;
    untrack(() => {
      list = "listen";
      player.tracksOf = null;
    });
  });
  // This work's playing started or stopped: new listening time and position.
  const playingHere = $derived(player.now?.code === work?.code && !!player.now?.playing);
  $effect(() => {
    playingHere;
    untrack(() => {
      if (audio) void loadAudio();
    });
  });

  function pickInstall(id: number) {
    pickedInstall = id;
    api.selectInstall(id).catch((e) => ui.toast(errorText(e), "error"));
  }

  /** Runs a change to this work, then shows the result here and in the grid. */
  async function change(f: () => Promise<unknown>) {
    if (!work) return;
    const code = work.code;
    try {
      await f();
      library.workChanged(code);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  const refreshing = $derived(fetcher.status.running && fetcher.status.current === work?.code);

  async function remove() {
    if (!work) return;
    try {
      await api.removeWork(work.id);
      ui.toast(`Removed ${work.code} from the library.`);
      onclose();
      await library.refresh();
      await fetcher.reload();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  $effect(() => {
    const prev = document.activeElement as HTMLElement | null;
    closeBtn?.focus();
    return () => prev?.focus();
  });

  function onkeydown(e: KeyboardEvent) {
    if (reader.open) return;
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
      return;
    }
    if (e.key !== "Tab" || !overlay) return;
    // The player bar stays in reach below the popup.
    const focusable = [overlay, ...document.querySelectorAll<HTMLElement>("[data-player-bar]")].flatMap((root) => [
      ...root.querySelectorAll<HTMLElement>(
        'button:not([disabled]), a[href], input:not([disabled]), select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ]);
    if (!focusable.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  /** Opens the work's DLsite page in the system browser, never inside the app's webview. */
  function openDlsite() {
    const url = work ? dlsiteUrl(work.code) : null;
    if (!url) return;
    api.openLink(url).catch((e) => ui.toast(errorText(e), "error"));
  }

  async function copyCode() {
    if (!work) return;
    try {
      await navigator.clipboard.writeText(work.code);
      ui.toast(`Copied ${work.code}.`);
    } catch {
      ui.toast("Couldn't copy the product code.", "error");
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="overlay" data-portal-root bind:this={overlay} transition:fade={{ duration: reduceMotion ? 0 : 160 }}>
  <div class="backdrop" style:background-image={`url("${backdrop}")`}></div>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={onclose}></div>

  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="work-title"
    data-testid="work-modal"
    transition:scale={{ start: 0.97, duration: reduceMotion ? 0 : 180 }}
  >
    <button class="close icon-btn" bind:this={closeBtn} onclick={onclose} aria-label="Close">
      <Icon name="close" size={20} />
    </button>

    {#if !work}
      <p class="loading">{loadError || "Loading…"}</p>
    {:else}
      <header class="head">
        <div class="thumb">
          <Cover
            {title}
            image={work.cover}
            ageRating={work.ageRating}
            lazy={false}
            revealed={revealCover}
            onreveal={() => (revealCover = !revealCover)}
          />
        </div>
        <div class="head-text">
          <h1 id="work-title">{title}</h1>
          {#if second}<div class="orig">{second}</div>{/if}
          <div class="head-meta">
            {#if work.circle}<span class="circle">{localized(work.circle, work.circleEn, settings.titleLanguage)}</span>{/if}
            <button class="link" onclick={openDlsite} title="Open this work's page on DLsite in your browser" data-testid="dlsite-link">
              DLsite <Icon name="external" size={13} />
            </button>
            <button
              class="link"
              disabled={refreshing}
              onclick={() => work && fetcher.refreshWork(work.id)}
              title="Fetch the details and cover from DLsite again"
              data-testid="refresh-work"
            >
              <Icon name="refresh" size={13} />
              {refreshing ? "Refreshing…" : "Refresh"}
            </button>
          </div>
        </div>
      </header>

      <div class="infobar">
        <div class="info"><span>Type</span>{work.typeKnown ? workTypeInfo(work.workType).label : "—"}</div>
        <div class="info"><span>Age rating</span>{ageLabel(work.ageRating)}</div>
        <div class="info"><span>Released</span>{formatDate(work.releaseDate)}</div>
        <div class="info">
          <span>Product code</span>
          <button class="code mono" onclick={copyCode} title="Copy the product code">
            {work.code} <Icon name="copy" size={13} />
          </button>
        </div>
        <div class="info"><span>Collections</span><Collections {work} /></div>
      </div>

      <div class="body">
        <section class="panel left">
          {#if list && audio?.state === "ready"}
            <ListenView {work} {audio} mode={list} onmode={(m) => (list = m)} onchoose={chooseVersion} onback={() => (list = null)} onreload={loadAudio} />
          {:else if texts && audio}
            <button class="btn small back" onclick={() => (texts = false)} data-testid="back"><Icon name="left" size={14} /> Details</button>
            <TextFiles {audio} onreload={loadAudio} />
          {:else}
          {#if work.fetchError || work.fetchState === "pending"}
            <p class="notice" data-testid="fetch-notice">
              {#if work.fetchState === "ok"}Last refresh: {work.fetchError} The saved details are kept.
              {:else}{work.fetchError ?? "Not fetched from DLsite yet."}{#if work.fromPurchases}{" "}These details are from your purchase list.{/if}{/if}
            </p>
          {/if}
          {#if !work.typeKnown && audio && guess}
            <TypeSuggestion {work} {audio} {book} {guess} {change} />
          {/if}
          {#if work.fetchState === "unavailable" && !work.fromPurchases}<CustomWork {work} {audio} {change} />{/if}
          <WorkInfo {work} />
          {#if work.fetchState !== "unavailable" || work.fromPurchases}<CustomWork {work} {audio} {change} />{/if}
          {/if}
        </section>
        <aside class="panel right">
          <OpenPanel
            {work}
            {audio}
            {book}
            {panel}
            {installId}
            {list}
            {texts}
            onlist={(m) => (list = m)}
            ontexts={() => ((list = null), (texts = true))}
            onbook={chooseBook}
            onfinished={(on) => change(async () => (await api.setFinished(work!.id, on), await loadBook()))}
            oninstall={pickInstall}
            onlook={look}
            onunlink={(id) => change(() => api.unlinkInstall(id))} onremove={remove}
          />
        </aside>
      </div>
    {/if}
  </div>
</div>

<style>
  /* Opaque base: the library must never show through, whether or not a cover loads. */
  .overlay {
    position: fixed;
    inset: 0 0 var(--player-height, 0px);
    z-index: 100;
    background: var(--bg);
    display: grid;
    place-items: center;
    padding: 24px;
    overflow: hidden;
  }
  .backdrop {
    position: absolute;
    inset: -60px;
    background-size: cover;
    background-position: center;
    filter: blur(40px) brightness(0.4) saturate(1.2);
    transform: scale(1.05);
  }
  .scrim {
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse at center, rgba(20, 26, 39, 0.2), rgba(20, 26, 39, 0.75));
  }
  /* Fixed height: the right panel never moves or resizes with the content.
     About 90% of the window, at least 760×560 (or the whole window when it's smaller),
     and at most 1400px wide so text lines stay readable. */
  .dialog {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(100%, max(760px, 90vw), 1400px);
    height: min(100%, max(560px, 90vh));
    overflow: hidden;
    padding: 28px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-strong);
    background: rgba(27, 35, 51, 0.35);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.5);
  }
  .back {
    margin-bottom: 14px;
  }
  .loading {
    margin: 60px 0;
    text-align: center;
    color: var(--muted);
  }
  .close {
    position: absolute;
    top: 16px;
    right: 16px;
    color: var(--text);
  }
  .head {
    display: flex;
    gap: 22px;
    align-items: flex-end;
    padding-right: 40px;
  }
  /* 4:3, like the grid cards. */
  .thumb {
    position: relative;
    flex: none;
    width: 220px;
    height: 165px;
    overflow: hidden;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  }
  .head-text {
    flex: 1;
    min-width: 0;
  }
  h1 {
    margin: 0;
    color: var(--text-strong);
    font-size: 30px;
    line-height: 1.2;
    font-weight: 800;
    /* Long DLsite titles: at most three lines. */
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    overflow: hidden;
  }
  .orig {
    margin-top: 6px;
    color: var(--muted);
    font-size: 15px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .head-meta {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 12px;
  }
  .circle {
    color: var(--text-strong);
    font-weight: 600;
  }
  .link,
  .code {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: none;
    background: none;
  }
  .link {
    color: var(--accent-strong);
    font-size: 13px;
  }
  .link:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .notice {
    margin: 0 0 18px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
    line-height: 1.5;
  }
  .link:hover {
    text-decoration: underline;
  }
  .code {
    color: var(--text-strong);
    font-size: 13px;
  }
  .code:hover {
    color: var(--accent-strong);
  }
  .infobar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 28px;
    margin: 22px 0 18px;
    padding: 12px 18px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--glass);
    backdrop-filter: blur(20px);
  }
  .info {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-strong);
  }
  .info > span {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(320px, 1fr);
    gap: 18px;
  }
  .panel {
    min-height: 0;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: var(--glass);
    backdrop-filter: blur(20px);
  }
  .panel.left {
    padding: 22px;
    overflow-x: hidden;
    overflow-y: auto;
  }
  /* OpenPanel keeps the open button fixed and scrolls only the area below it. */
  .panel.right {
    overflow: hidden;
  }
  /* Short windows: a compact header leaves more room for the panels. */
  @media (max-height: 780px) {
    .dialog {
      padding: 18px 22px;
    }
    .thumb {
      width: 128px;
      height: 96px;
    }
    h1 {
      font-size: 24px;
      -webkit-line-clamp: 2;
      line-clamp: 2;
    }
    .head-meta {
      margin-top: 8px;
    }
    .infobar {
      margin: 12px 0 12px;
      padding: 8px 14px;
    }
  }
  @media (max-width: 820px) {
    .dialog {
      overflow-y: auto;
    }
    .body {
      flex: none;
      grid-template-columns: 1fr;
    }
  }
</style>
