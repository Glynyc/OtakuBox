<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { localized } from "../lib/titles";
  import type { NameKind, WorkDetail } from "../lib/types";

  let { work }: { work: WorkDetail } = $props();

  const lang = $derived(settings.titleLanguage);
  const description = $derived(localized(work.description, work.descriptionEn, lang));
  const english = $derived(lang === "en" && work.tagsEn.length > 0);
  const tags = $derived(english ? work.tagsEn : work.tags);
  const tagKeys = $derived(english ? work.tagsEnKeys : work.tagKeys);

  /** Adds the chip to the library's filters and shows the result. */
  function show(kind: NameKind, key: string | null | undefined) {
    if (!key) return;
    ui.page = "library";
    library.close();
    void library.addFilter(kind, key);
  }
</script>

<div class="info">
  {#if description}
    <p class="desc">{description}</p>
  {/if}

  {#if work.circle}
    <section>
      <h3>Circle</h3>
      <div class="chips">
        <button class="chip" title="Show this circle's works" data-testid="circle-chip" onclick={() => show("circle", work.circleKey)}>
          {localized(work.circle, work.circleEn, lang)}
        </button>
      </div>
    </section>
  {/if}

  {#if work.voiceActors.length}
    <section>
      <h3>Voice actors</h3>
      <div class="chips" data-testid="voice-actors">
        {#each work.voiceActors as va, i (va)}
          <button class="chip" title="Show works with this voice actor" onclick={() => show("voiceActor", work.voiceActorKeys[i])}>{va}</button>
        {/each}
      </div>
    </section>
  {/if}

  {#if tags.length}
    <section>
      <h3>Tags</h3>
      <div class="chips" data-testid="tags">
        {#each tags as tag, i (tag)}
          <button class="chip" title="Show works with this tag" onclick={() => show("tag", tagKeys[i])}>{tag}</button>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .info {
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .desc {
    margin: 0;
    max-width: 70ch;
    line-height: 1.65;
  }
  h3 {
    margin: 0 0 8px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }
  .chip:hover {
    border-color: var(--accent);
    color: var(--text-strong);
  }
</style>
