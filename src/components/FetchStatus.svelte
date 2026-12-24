<!-- The top bar's DLsite fetch progress. Hidden when there's nothing to say. -->
<script lang="ts">
  import { fetcher } from "../lib/stores/fetch.svelte";
  const s = $derived(fetcher.status);
</script>

{#if s.running}
  <div class="fetch" data-testid="fetch-status">
    <span class="text">Fetching from DLsite: {Math.min(s.done + 1, s.total)} of {s.total}</span>
    <progress max={s.total} value={s.done}></progress>
    <button class="btn small" onclick={fetcher.stop}>Stop</button>
  </div>
{:else if s.pending > 0}
  <div class="fetch" data-testid="fetch-status">
    <span class="text" title={s.message}>{s.pending} not fetched yet{s.message ? `. ${s.message}` : ""}</span>
    <button class="btn small" onclick={fetcher.resume}>Continue</button>
  </div>
{/if}

<style>
  .fetch {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    color: var(--muted);
    font-size: 12.5px;
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  progress {
    width: 90px;
    height: 6px;
    accent-color: var(--accent);
  }
</style>
