<!-- Add works: scan the library folders and confirm what to add, or paste product codes. -->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { isCode } from "../lib/codes";
  import { fetchTime } from "../lib/format";
  import { fetcher } from "../lib/stores/fetch.svelte";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { CodePreview, LibraryRoot, ScanItem, ScanReport } from "../lib/types";
  import LibraryFolders from "./LibraryFolders.svelte";
  import Purchases from "./Purchases.svelte";

  let roots = $state<LibraryRoot[]>([]);
  let busy = $state(false);
  let report = $state<ScanReport | null>(null);
  /** Per scan item: ticked, and the chosen or typed code. */
  let picks = $state<{ on: boolean; code: string }[]>([]);

  const coded = $derived(report?.items.filter((i) => i.status === "new" || i.status === "newFolder") ?? []);
  const unmatched = $derived(report?.items.filter((i) => i.status === "unmatched") ?? []);
  const linked = $derived(report?.items.filter((i) => i.status === "linked").length ?? 0);
  const typed = (i: ScanItem) => picks[i.id].code.trim().toUpperCase();
  const choices = $derived([
    ...coded.filter((i) => picks[i.id].on && picks[i.id].code).map((i) => ({ id: i.id, code: picks[i.id].code })),
    ...unmatched.filter((i) => isCode(typed(i))).map((i) => ({ id: i.id, code: typed(i) })),
  ]);
  /** A name with several codes needs a choice before it can be added. */
  const undecided = $derived(coded.filter((i) => picks[i.id].on && !picks[i.id].code).length);

  async function run(f: () => Promise<void>) {
    busy = true;
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      busy = false;
    }
  }

  const scan = () =>
    run(async () => {
      const r = await api.scanRoots();
      picks = r.items.map((i) => ({ on: true, code: i.codes.length === 1 ? i.codes[0] : "" }));
      report = r;
      roots = await api.listRoots();
      await library.refresh(); // missing folders
    });

  async function added(works: number, what: string) {
    ui.toast(works ? `Added ${works} work${works === 1 ? "" : "s"}.` : what);
    ui.page = "library";
    await Promise.all([library.refresh(), fetcher.reload()]);
  }

  const addScanned = () =>
    run(async () => {
      const a = await api.applyScan(choices);
      report = null;
      await added(a.works, `Linked ${a.folders} folder${a.folders === 1 ? "" : "s"}.`);
    });

  // ── By code ──
  let text = $state("");
  let preview = $state<CodePreview[]>([]);
  const fresh = $derived(preview.filter((p) => !p.inLibrary).length);
  $effect(() => {
    const t = text;
    const timer = setTimeout(async () => {
      try {
        const p = await api.previewCodes(t);
        if (t === text) preview = p;
      } catch (e) {
        ui.toast(errorText(e), "error");
      }
    }, 150);
    return () => clearTimeout(timer);
  });

  const addCodes = () =>
    run(async () => {
      const n = await api.addCodes(text);
      text = "";
      await added(n, "Those works are already in your library.");
    });
</script>

<div class="page">
  <h1>Add works</h1>

  <section class="card">
    <h2>From your folders</h2>
    <LibraryFolders bind:roots />
    <button class="btn primary scan" disabled={busy || !roots.length} onclick={scan} data-testid="scan">
      {busy ? "Working…" : "Scan for works"}
    </button>

    {#if report}
      <div class="review" data-testid="scan-review">
        {#each report.errors as e (e)}<p class="error-box">{e}</p>{/each}

        <h3>Works found ({coded.length})</h3>
        {#each coded as i (i.id)}
          <div class="item">
            <input type="checkbox" bind:checked={picks[i.id].on} aria-label="Add {i.path}" />
            <span class="path">{i.path}</span>
            {#if i.status === "newFolder"}<span class="tag">Already in library, links this {i.isFile ? "file" : "folder"}</span>{/if}
            {#if i.codes.length > 1}
              <select class="ctl" bind:value={picks[i.id].code} aria-label="Product code for {i.path}">
                <option value="">Choose a code…</option>
                {#each i.codes as c (c)}<option>{c}</option>{/each}
              </select>
            {:else}
              <span class="mono">{i.codes[0]}</span>
            {/if}
          </div>
        {:else}
          <p class="hint">Nothing new.</p>
        {/each}

        {#if unmatched.length}
          <h3>Folders without a product code ({unmatched.length})</h3>
          <p class="hint">Type the code to link one, or leave it empty to skip it.</p>
          {#each unmatched as i (i.id)}
            <div class="item">
              <span class="path">{i.path}</span>
              <input
                class={["input", "code", { bad: typed(i) && !isCode(typed(i)) }]}
                placeholder="RJ…"
                spellcheck="false"
                bind:value={picks[i.id].code}
                aria-label="Product code for {i.path}"
              />
            </div>
          {/each}
        {/if}

        <p class="hint">
          {linked} already linked.
          {#if report.missing}{report.missing} linked folder{report.missing === 1 ? " is" : "s are"} missing; the works stay in your library.{/if}
        </p>
        {#if report.skipped.length}
          <details class="hint">
            <summary>{report.skipped.length} skipped</summary>
            {#each report.skipped as s (s)}<div class="mono">{s}</div>{/each}
          </details>
        {/if}

        <div class="row">
          <button class="btn primary" disabled={busy || !choices.length || undecided > 0} onclick={addScanned} data-testid="add-scanned">
            Add {choices.length}
          </button>
          <button class="btn" onclick={() => (report = null)}>Cancel</button>
          {#if undecided}<span class="hint">Choose a code for {undecided} item{undecided === 1 ? "" : "s"}, or untick {undecided === 1 ? "it" : "them"}.</span>{/if}
        </div>
      </div>
    {/if}
  </section>

  <Purchases {added} />

  <section class="card">
    <h2>By product code</h2>
    <textarea class="input" rows="4" bind:value={text} placeholder="Paste one or many codes, in any text" aria-label="Product codes" spellcheck="false" data-testid="codes"></textarea>
    {#if preview.length}
      <div class="chips">
        {#each preview as p (p.code)}
          <span class={["chip", "mono", { known: p.inLibrary }]}>{p.code}{p.inLibrary ? " · in library" : ""}</span>
        {/each}
      </div>
    {/if}
    <div class="row">
      <button class="btn primary" disabled={busy || !fresh} onclick={addCodes} data-testid="add-codes">Add {fresh || ""}</button>
      {#if fresh}<span class="hint">Fetching their details takes {fetchTime(fresh)}, in the background.</span>{/if}
    </div>
  </section>
</div>

<style>
  .page {
    max-width: 860px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 20px;
    color: var(--text-strong);
    font-size: 26px;
  }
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
  .scan {
    margin-top: 16px;
  }
  .review {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    padding: 4px 0;
    border-bottom: 1px solid var(--border);
  }
  .item input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .path {
    flex: 1;
    min-width: 0;
    word-break: break-word;
  }
  .tag {
    color: var(--muted);
    font-size: 12px;
  }
  .code {
    width: 140px;
  }
  .code.bad {
    border-color: #b5534f;
  }
  textarea {
    resize: vertical;
    font: inherit;
  }
  .chips,
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
  }
  .chip {
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
  }
  .known {
    color: var(--muted);
  }
</style>
