<!--
  Details of the user's own: they stay on top of anything DLsite sends, now or later, until
  they're cleared. Suggestions from the files only fill in the form (or, for a cover, wait for
  a click); nothing is taken by itself.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { coverBlur } from "../lib/blur";
  import { addToList, joinList, splitList } from "../lib/listen";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, Details, Suggestions, WorkDetail, WorkType } from "../lib/types";
  import { WORK_TYPES } from "../lib/worktype";
  import Icon from "./Icon.svelte";

  let { work, audio, change }: { work: WorkDetail; audio: AudioInfo | null; change: (f: () => Promise<unknown>) => Promise<void> } = $props();

  let open = $state(untrack(() => work.fetchState === "unavailable"));

  // What's saved, as text; the fields start over only when that changes.
  const saved = $derived({
    title: work.custom.title ?? "",
    circle: work.custom.circle ?? "",
    voiceActors: joinList(work.custom.voiceActors),
    tags: joinList(work.custom.tags),
    type: work.custom.workType ?? "",
  });
  const savedKey = $derived(JSON.stringify(saved));
  let form = $state(untrack(() => ({ ...saved })));
  $effect(() => {
    savedKey;
    untrack(() => (form = { ...saved }));
  });
  const dirty = $derived(JSON.stringify(form) !== savedKey);
  const any = $derived(Object.values(saved).some(Boolean));

  const details = (): Details => ({
    title: form.title.trim() || null,
    circle: form.circle.trim() || null,
    voiceActors: splitList(form.voiceActors),
    tags: splitList(form.tags),
    workType: (form.type || null) as WorkType | null,
  });
  const NONE: Details = { title: null, circle: null, voiceActors: [], tags: [], workType: null };

  let found = $state<Suggestions | null>(null);
  let looking = $state(false);
  /** Pictures of an R-18 work stay blurred until asked for. */
  let reveal = $state(false);
  const blurred = $derived(!!coverBlur(work.ageRating, settings.blurAdultCovers) && !reveal);
  // Its picture numbers belong to one list of files.
  $effect(() => {
    audio?.installId;
    audio?.revision;
    untrack(() => (found = null));
  });

  async function look() {
    if (!audio) return;
    looking = true;
    try {
      found = await api.fileSuggestions(audio.installId, audio.revision);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      looking = false;
    }
  }
  const empty = $derived(!!found && !found.titles.length && !found.artists.length && !found.covers.length);
</script>

<section data-testid="custom-work">
  <button class="toggle" aria-expanded={open} onclick={() => (open = !open)} data-testid="edit-details">
    <span class={["chev", { up: open }]}><Icon name="chevron" size={14} /></span> Your own details
    {#if any || work.hasCustomCover}<span class="tag">Set</span>{/if}
  </button>

  {#if open}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void change(() => api.setDetails(work.id, details()));
      }}
    >
      <label><span>Title</span><input class="input" placeholder={work.customTitle ? "" : (work.titleEn ?? work.titleJa)} bind:value={form.title} data-testid="custom-title" /></label>
      <label><span>Circle</span><input class="input" placeholder={work.custom.circle ? "" : work.circle} bind:value={form.circle} data-testid="custom-circle" /></label>
      <label>
        <span>Voice actors</span>
        <input class="input" placeholder={work.custom.voiceActors.length ? "" : joinList(work.voiceActors) || "Separate names with commas"} bind:value={form.voiceActors} data-testid="custom-voice-actors" />
      </label>
      <label>
        <span>Tags</span>
        <input class="input" placeholder={work.custom.tags.length ? "" : joinList(work.tags) || "Separate tags with commas"} bind:value={form.tags} data-testid="custom-tags" />
      </label>
      <label>
        <span>Type</span>
        <select class="input" bind:value={form.type} data-testid="custom-type">
          <option value="">{work.fetchState === "ok" ? "As on DLsite" : "Not set"}</option>
          {#each WORK_TYPES as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
        </select>
      </label>
      <div class="row">
        <button class="btn primary" disabled={!dirty} data-testid="save-details">Save</button>
        {#if dirty}<button type="button" class="btn" onclick={() => (form = { ...saved })}>Undo changes</button>{/if}
        {#if any}<button type="button" class="btn" onclick={() => change(() => api.setDetails(work.id, NONE))}>Clear all</button>{/if}
        <span class="grow"></span>
        <button type="button" class="btn" onclick={() => change(() => api.pickCustomCover(work.id))}>
          {work.hasCustomCover ? "Change cover…" : "Choose cover…"}
        </button>
        {#if work.hasCustomCover}
          <button type="button" class="btn" onclick={() => change(() => api.clearCustomCover(work.id))}>Clear cover</button>
        {/if}
      </div>
    </form>
    <p class="hint">
      What you set shows in place of DLsite's, and a refresh never changes it. Empty fields show what DLsite has. Covers are
      copied into OtakuBox's data folder.
    </p>

    {#if audio && audio.state !== "missing"}
      {#if !found}
        <button class="btn small" disabled={looking} onclick={look} data-testid="suggestions">
          {looking ? "Reading the files…" : "Suggestions from the files"}
        </button>
      {:else if empty}
        <p class="hint">The files have no usable tags or pictures.</p>
      {:else}
        <div class="found" data-testid="suggestion-list">
          {#each found.titles as t (t)}
            <div class="line"><span class="what">Album</span><span class="value">{t}</span>
              <button class="btn small" onclick={() => (form.title = t)}>Title</button></div>
          {/each}
          {#each found.artists as a (a)}
            <div class="line"><span class="what">Artist</span><span class="value">{a}</span>
              <button class="btn small" onclick={() => (form.circle = a)}>Circle</button>
              <button class="btn small" onclick={() => (form.voiceActors = addToList(form.voiceActors, a))}>Voice actor</button></div>
          {/each}
          {#each found.voiceActors as v (v)}
            <div class="line"><span class="what">CV</span><span class="value">{v}</span>
              <button class="btn small" onclick={() => (form.voiceActors = addToList(form.voiceActors, v))}>Voice actor</button></div>
          {/each}
          <p class="hint">These fill in the form above. Nothing is saved until you press Save.</p>
          {#if found.covers.length}
            <div class="covers">
              {#each found.covers as c (c.id)}
                <button class="cover" title={`Use as cover: ${c.name}`} onclick={() => change(() => api.useCover(audio!.installId, audio!.revision, c.id))}>
                  <span class="pic"><img class={{ blurred }} src={api.workImage(audio.installId, audio.revision, c.id)} alt="" loading="lazy" /></span>
                  <span class="name">{c.name}</span>
                </button>
              {/each}
            </div>
            <p class="hint">
              Press a picture to use it as the cover.
              {#if blurred}<button class="link" onclick={() => (reveal = true)}>Show images</button>{/if}
            </p>
          {/if}
        </div>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section {
    margin: 0 0 22px;
  }
  :global(.info) + section {
    margin-top: 22px;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0;
    border: none;
    background: none;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .toggle:hover {
    color: var(--text-strong);
  }
  .chev {
    display: inline-flex;
    transform: rotate(-90deg);
  }
  .chev.up {
    transform: none;
  }
  .tag {
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(111, 139, 179, 0.3);
    color: var(--text);
    letter-spacing: 0;
    text-transform: none;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 12px 0 8px;
  }
  label {
    display: grid;
    grid-template-columns: 96px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
  }
  label > span {
    color: var(--muted);
    font-size: 12.5px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 4px;
  }
  .grow {
    flex: 1;
  }
  .hint {
    margin: 0 0 10px;
  }
  .found {
    padding: 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: rgba(10, 14, 22, 0.3);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .what {
    flex: none;
    width: 46px;
    color: var(--muted);
    font-size: 12px;
  }
  .value {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .covers {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 10px;
    margin-bottom: 8px;
  }
  .cover {
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
  }
  .pic {
    display: block;
    height: 90px;
    overflow: hidden;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(0, 0, 0, 0.3);
  }
  .cover:hover .pic {
    border-color: var(--accent-strong);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  img.blurred {
    filter: blur(14px);
  }
  .name {
    display: block;
    margin-top: 4px;
    overflow: hidden;
    color: var(--muted);
    font-size: 11.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
  }
</style>
