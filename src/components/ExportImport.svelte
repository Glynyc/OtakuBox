<!-- Settings: the library as one file, and back. An import shows what it would add first. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { fetchTime, formatDate } from "../lib/format";
  import { collections } from "../lib/stores/collections.svelte";
  import { fetcher } from "../lib/stores/fetch.svelte";
  import { library } from "../lib/stores/library.svelte";
  import type { ExportInfo, ImportPreview, ImportReport } from "../lib/types";

  let info = $state<ExportInfo | null>(null);
  let preview = $state<ImportPreview | null>(null);
  const r = $derived(preview?.report);
  let busy = $state(false);
  let error = $state("");
  let saved = $state("");
  let done = $state<{ report: ImportReport; backup: string } | null>(null);

  const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

  /** What an import adds, without the lines that would say 0. */
  function lines(r: ImportReport): string[] {
    const all: [number, string][] = [
      [r.works, `${count(r.works, "new work")}, with the date you first added ${r.works === 1 ? "it" : "them"}`],
      [r.details, `DLsite details for ${count(r.details, "work")}`],
      [r.collections, count(r.collections, "new collection")],
      [r.members, `${count(r.members, "work")} put into collections`],
      [r.playSessions, count(r.playSessions, "play session")],
      [r.listenSessions, count(r.listenSessions, "listening session")],
      [r.finished, count(r.finished, "finished mark")],
    ];
    return all.filter(([n]) => n > 0).map(([, text]) => text);
  }

  onMount(() => run(async () => void (info = await api.exportInfo())));

  async function run(f: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await f();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  const save = () =>
    run(async () => {
      saved = "";
      saved = (await api.exportLibrary()) ?? "";
    });

  const choose = () =>
    run(async () => {
      done = null;
      preview = null;
      preview = await api.chooseImport();
    });

  const apply = () =>
    run(async () => {
      const id = preview!.id;
      preview = null;
      done = await api.applyImport(id);
      [info] = await Promise.all([api.exportInfo(), library.refresh(), collections.load(), fetcher.reload()]);
    });
</script>

<p class="hint">
  An export is one file with your works and the dates you added them, your own details, collections, finished marks,
  reader view settings, playtime, listening time, and the details DLsite gave. Works you removed are in it too, as far as
  OtakuBox still knows them.
</p>
<p class="notice" data-testid="export-readable">
  <strong>Anyone who opens the file can read it.</strong> It lists your works, the R-18 ones included, and when you played,
  listened to and read them. Think of that before you share it.
</p>
<p class="hint">
  <strong>It isn't a full backup.</strong> Left out: folder links, launch settings, app settings, covers (your own ones
  too), the purchase list, your DLsite login, and the places where you stopped listening or reading. Game saves aren't in
  it either.
</p>

{#if info && info.onlyCode > 0}
  <p class="hint" data-testid="export-only-code">
    {count(info.onlyCode, "work")} will be saved without a title, only with {info.onlyCode === 1 ? "its" : "their"} code
    and anything you set yourself, because OtakuBox has no DLsite details for {info.onlyCode === 1 ? "it" : "them"}.
    {#if info.fromPurchases > 0}
      For {info.fromPurchases === info.onlyCode ? "" : `${info.fromPurchases} of them, `}the title comes from your purchase
      list: logging in and syncing after an import brings it back, if DLsite still returns it.
    {/if}
    A title that comes from a folder's name is back after you scan the folder again.
  </p>
{/if}

<div class="row">
  <button class="btn primary" disabled={busy || !info?.works} onclick={save} data-testid="export">Export library…</button>
  <button class="btn" disabled={busy} onclick={choose} data-testid="import">Import a file…</button>
</div>

{#if error}<p class="error-box" role="alert" data-testid="export-error">{error}</p>{/if}
{#if saved}<p class="result" role="status" data-testid="exported">Exported to <span class="mono">{saved}</span></p>{/if}

{#if preview && r}
  <div class="preview" data-testid="import-preview">
    <h3>{preview.name}</h3>
    <p class="hint">Exported on {formatDate(preview.exportedAt)}. The whole file was checked.</p>
    {#if r.anything}
      <p>Importing adds:</p>
      <ul>
        {#each lines(r) as line (line)}<li>{line}</li>{:else}<li>A few reader settings and dates</li>{/each}
      </ul>
      {#if r.known > 0}
        <p class="hint">{count(r.known, "work")} in the file {r.known === 1 ? "is" : "are"} in your library already, and {r.known === 1 ? "keeps its" : "keep their"} own details and date added.</p>
      {/if}
      {#if r.removed > 0}
        <p class="hint">
          The file also has times, collections or finished marks of {count(r.removed, "work")} that won't be in the library.
          They're kept, without adding the {r.removed === 1 ? "work" : "works"}.
        </p>
      {/if}
      {#if r.covers + r.unfetched > 0}
        <p class="hint" data-testid="import-requests">
          Then OtakuBox asks DLsite for {[r.covers ? count(r.covers, "cover") : "", r.unfetched ? `the details of ${count(r.unfetched, "work")}` : ""].filter(Boolean).join(" and ")},
          one at a time: {fetchTime(r.covers / 3 + r.unfetched)}. You can stop that at any time.
        </p>
      {/if}
      <p class="hint">Nothing is removed or replaced. Your library is backed up first.</p>
    {:else}
      <p>Your library already has everything in this file.</p>
    {/if}
    <div class="row">
      {#if r.anything}<button class="btn primary" disabled={busy} onclick={apply} data-testid="apply-import">Import</button>{/if}
      <button class="btn" disabled={busy} onclick={() => (preview = null)}>{r.anything ? "Cancel" : "Close"}</button>
    </div>
  </div>
{/if}

{#if done}
  <div class="preview" role="status" data-testid="imported">
    <p>Imported:</p>
    <ul>
      {#each lines(done.report) as line (line)}<li>{line}</li>{:else}<li>A few reader settings and dates</li>{/each}
    </ul>
    <p class="hint">Your library as it was before: <span class="mono">{done.backup}</span></p>
  </div>
{/if}

<style>
  p {
    margin: 0 0 12px;
  }
  .notice {
    padding: 10px 14px;
    border-left: 3px solid var(--accent);
    border-radius: var(--radius-sm, 6px);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--text);
    font-size: 13px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 16px;
  }
  .error-box,
  .result {
    margin: 14px 0 0;
  }
  .preview {
    margin-top: 18px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  .preview h3 {
    margin: 0 0 4px;
    color: var(--text-strong);
    font-size: 14px;
    word-break: break-all;
  }
  ul {
    margin: 0 0 12px;
    padding-left: 20px;
    line-height: 1.7;
  }
  .mono {
    word-break: break-all;
  }
</style>
