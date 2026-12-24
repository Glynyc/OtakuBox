<!--
  Opening a work to read. The button goes on where the user stopped. A work that is only a PDF
  opens in the system's viewer. `children` (the folders) goes at the end of the scrolling part.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { api, errorText } from "../lib/api";
  import { formatDate } from "../lib/format";
  import { readLabel } from "../lib/reader";
  import { reader } from "../lib/stores/reader.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, BookInfo, ListMode, WorkDetail } from "../lib/types";
  import { workTypeInfo } from "../lib/worktype";
  import Icon from "./Icon.svelte";

  let {
    work,
    audio,
    book,
    installId,
    list,
    texts,
    onlist,
    ontexts,
    onbook,
    onfinished,
    oninstall,
    onlook,
    children,
  }: {
    work: WorkDetail;
    audio: AudioInfo | null;
    book: BookInfo | null;
    installId: number | null;
    list: ListMode | null;
    texts: boolean;
    onlist: (m: ListMode) => void;
    ontexts: () => void;
    onbook: (version: number) => void;
    onfinished: (on: boolean) => void;
    oninstall: (id: number) => void;
    onlook: () => Promise<void>;
    children: Snippet;
  } = $props();

  const type = $derived(work.workType === "cg" ? "cg" : "manga");
  const icon = $derived(workTypeInfo(type).openIcon);
  const available = $derived(work.installs.filter((i) => !i.missing));
  const chosen = $derived(book?.versions[book.version] ?? null);
  const pdfs = $derived(audio?.pdfs ?? []);
  const tracks = $derived(audio?.versions.reduce((n, v) => n + v.tracks.length, 0) ?? 0);

  function open(page: number) {
    if (book) reader.show(work, book, page);
  }
  async function openPdf(n: number) {
    if (!audio) return;
    try {
      await api.openPdf(audio.installId, audio.revision, n);
      ui.toast("Opening in your PDF viewer…");
    } catch (e) {
      ui.toast(errorText(e), "error");
      await onlook();
    }
  }
</script>

<div class="read" data-testid="read-panel">
  {#if available.length > 1}
    <label class="which">
      <span>Folder</span>
      <select class="input" value={installId} onchange={(e) => oninstall(Number(e.currentTarget.value))}>
        {#each available as i (i.id)}<option value={i.id}>{i.path.split("/").pop()}</option>{/each}
      </select>
    </label>
  {/if}

  {#if installId === null || !book || !audio}
    <button class="btn primary big" disabled data-testid="open-button"><Icon name={icon} size={20} /> {readLabel(type, null)}</button>
    {#if installId !== null}<p class="hint">Looking for pages…</p>{/if}
  {:else if chosen}
    <button class="btn primary big" onclick={() => open(chosen.resume ?? 0)} data-testid="open-button"><Icon name={icon} size={20} /> {readLabel(type, chosen)}</button>
    {#if chosen.resume}<button class="btn second" onclick={() => open(0)} data-testid="start-over">Start over</button>{/if}
  {:else if book.state === "missing"}
    <div class="box"><strong>Not found</strong><p>This folder isn't there right now. Is its drive connected?</p></div>
  {:else if pdfs.length}
    <button class="btn primary big" onclick={() => (pdfs.length === 1 ? openPdf(0) : ontexts())} data-testid="open-button"><Icon name={icon} size={20} /> {readLabel(type, null)}</button>
    <p class="hint">{pdfs.length === 1 ? "This work is a PDF. It opens in your PDF viewer." : "This work is several PDFs. Pick one on the left to open it in your PDF viewer."}</p>
  {:else if book.problems.length}
    <div class="box" data-testid="cannot-open"><strong>Can't be opened</strong><p>The pages are in an archive that OtakuBox can't open. The reason is below.</p></div>
  {:else if book.state === "archives"}
    <div class="box" data-testid="needs-unpacking">
      <strong>Needs unpacking</strong>
      <p>
        The reader opens folders and ZIP or CBZ files, but not what's in here. Unpack it with your archive manager, then press
        Look again. OtakuBox doesn't change your library folders, so it can't do this for you.
      </p>
    </div>
  {:else}
    <div class="box"><strong>Nothing to read</strong><p>No pictures or PDFs were found in this folder.</p></div>
  {/if}

  <div class="scroll">
    {#if book && audio && book.state !== "missing"}
      {#each book.problems as p (p.name)}
        <p class="problem" data-testid="archive-problem"><strong>{p.name}</strong> {p.text}</p>
      {/each}
      {#if chosen}
        <h3>{book.versions.length === 1 ? "Pages" : `Version (${book.versions.length} to choose from)`}</h3>
        {#if book.versions.length > 1}
          <div class="versions" role="radiogroup" aria-label="Version" data-testid="versions">
            {#each book.versions as v, i (v.n)}
              <button role="radio" aria-checked={i === book.version} class={["version", { on: i === book.version }]} onclick={() => onbook(i)}>{v.name} <span>{v.format}</span></button>
            {/each}
          </div>
        {/if}
        <p class="line">
          {chosen.name}
          <span class="muted">· {chosen.format} · {chosen.pages} page{chosen.pages === 1 ? "" : "s"}{chosen.size ? ` · ${chosen.size[0]} × ${chosen.size[1]}` : ""}</span>
        </p>
        <label class="finished">
          <input type="checkbox" checked={!!book.finishedAt} onchange={(e) => onfinished(e.currentTarget.checked)} data-testid="finished" />
          Finished {#if book.finishedAt}<span class="muted">on {formatDate(book.finishedAt)}</span>{/if}
        </label>
      {/if}
      <div class="more">
        {#if chosen}
          {#each pdfs.slice(0, 3) as name, n (n)}
            <button class="btn small" onclick={() => openPdf(n)} title={name} data-testid="open-pdf"><span class="cut">{name}</span> <Icon name="external" size={12} /></button>
          {/each}
        {/if}
        {#if audio.texts.length || pdfs.length > 3}<button class="btn small" disabled={texts} onclick={ontexts} data-testid="open-texts">Text files ({audio.texts.length + pdfs.length})</button>{/if}
        {#if tracks}<button class="btn small" disabled={!!list} onclick={() => onlist("watch")} data-testid="open-tracks">Audio and video ({tracks})</button>{/if}
        <button class="btn small" onclick={() => onlook()}>Look again</button>
      </div>
    {/if}
    <div class="rest">{@render children()}</div>
  </div>
</div>

<style>
  .read {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    padding: 22px;
  }
  .which {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
    color: var(--muted);
    font-size: 12.5px;
  }
  select {
    flex: 1;
    min-width: 0;
  }
  .big {
    flex: none;
    height: 52px;
    font-size: 17px;
    letter-spacing: 0.02em;
  }
  .second {
    flex: none;
    margin-top: 10px;
  }
  .hint {
    margin: 10px 0 0;
  }
  .box,
  .problem {
    flex: none;
    padding: 14px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
    line-height: 1.5;
  }
  .problem {
    margin: 0 0 14px;
    padding: 10px 12px;
    overflow-wrap: anywhere;
  }
  strong {
    color: var(--text-strong);
  }
  .box p {
    margin: 6px 0 0;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-top: 20px;
    padding-top: 18px;
    border-top: 1px solid var(--border);
  }
  h3 {
    margin: 0 0 8px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .versions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 12px;
  }
  .version {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    padding: 4px 12px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: rgba(255, 255, 255, 0.04);
    text-align: left;
  }
  .version.on {
    border-color: var(--accent-strong);
    background: rgba(111, 139, 179, 0.35);
    color: var(--text-strong);
  }
  .version span,
  .muted {
    color: var(--muted);
  }
  .line {
    margin: 0 0 14px;
    overflow-wrap: anywhere;
  }
  .finished {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
  }
  .finished input {
    accent-color: var(--accent-strong);
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .more .btn {
    max-width: 100%;
  }
  .cut {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rest {
    margin-top: 22px;
  }
</style>
