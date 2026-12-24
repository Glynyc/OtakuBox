<!-- What the user did with a work: its times and finished mark. They need no folder. -->
<script lang="ts">
  import { formatDate, playtime } from "../lib/format";
  import type { WorkDetail } from "../lib/types";

  /** `finished`: say so here; the reader's panel has its own checkbox for it. */
  let { work, finished }: { work: WorkDetail; finished: boolean } = $props();
  const done = $derived(finished ? work.finishedAt : null);
</script>

{#if work.playedS > 0 || work.listenedS > 0 || done}
  <div class="history" data-testid="history">
    {#if work.playedS > 0}<p data-testid="playtime">Played {playtime(work.playedS)} · last on {formatDate(work.lastPlayed)}</p>{/if}
    {#if work.listenedS > 0}<p data-testid="listened">Listened {playtime(work.listenedS)} · last on {formatDate(work.lastListened)}</p>{/if}
    {#if done}<p data-testid="finished-on">Finished on {formatDate(done)}</p>{/if}
  </div>
{/if}

<style>
  .history {
    margin-bottom: 20px;
    color: var(--muted);
  }
  p {
    margin: 0 0 4px;
  }
</style>
