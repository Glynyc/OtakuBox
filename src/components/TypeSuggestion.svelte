<!-- For works DLsite says nothing about: what the files look like. Set only on a click. -->
<script lang="ts">
  import { api } from "../lib/api";
  import type { AudioInfo, BookInfo, WorkDetail, WorkType } from "../lib/types";
  import { WORK_TYPES, workTypeInfo } from "../lib/worktype";

  let { work, audio, book, guess, change }: { work: WorkDetail; audio: AudioInfo; book: BookInfo | null; guess: WorkType; change: (f: () => Promise<unknown>) => Promise<void> } = $props();

  const tracks = $derived(audio.versions.reduce((n, v) => n + v.tracks.length, 0));
  const pages = $derived(book?.versions[book.version]?.pages ?? 0);
  const use = (type: WorkType) => change(() => api.setDetails(work.id, { ...$state.snapshot(work.custom), workType: type }));
</script>

<div class="suggest" data-testid="type-suggestion">
  <span class="text">
    Looks like <strong>{workTypeInfo(guess).label}</strong>{#if guess === "voice" || guess === "video"}
      <span class="hint">&nbsp;({tracks} {guess === "video" ? "video" : "playable"} file{tracks === 1 ? "" : "s"})</span>{:else if guess === "manga" && pages}
      <span class="hint">&nbsp;({pages} page{pages === 1 ? "" : "s"}; it could also be CG)</span>{/if}
  </span>
  <button class="btn small primary" onclick={() => use(guess)}>Use</button>
  <select class="input" aria-label="Another type" value="" onchange={(e) => use(e.currentTarget.value as WorkType)}>
    <option value="" disabled>Another type…</option>
    {#each WORK_TYPES.filter((t) => t.type !== guess) as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
  </select>
</div>

<style>
  .suggest {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-bottom: 18px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
  }
  .text {
    flex: 1;
    min-width: 180px;
  }
  strong {
    color: var(--text-strong);
  }
  select {
    width: auto;
    min-height: 28px;
    padding: 3px 8px;
    font-size: 12px;
  }
</style>
