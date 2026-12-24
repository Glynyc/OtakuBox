<!--
  The popup's right panel: the open button, which changes with the work type, and where the
  work is installed. Games, works to listen to and works to read have their own panels; the
  rest open in the file manager.
-->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { openPlay } from "../lib/play";
  import { jobs } from "../lib/stores/jobs.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, BookInfo, ListMode, WorkDetail } from "../lib/types";
  import AudioPanel from "./AudioPanel.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import GamePanel from "./GamePanel.svelte";
  import History from "./History.svelte";
  import Icon from "./Icon.svelte";
  import ReadPanel from "./ReadPanel.svelte";

  let {
    work,
    audio,
    book,
    panel,
    installId,
    list,
    texts,
    onlist,
    ontexts,
    onbook,
    onfinished,
    oninstall,
    onlook,
    onunlink,
    onremove,
  }: {
    work: WorkDetail;
    /** null: not looked at yet, or not installed. */
    audio: AudioInfo | null;
    /** The same, for pages. */
    book: BookInfo | null;
    panel: "game" | "audio" | "read" | "other";
    installId: number | null;
    /** The track list is open, in this mode. */
    list: ListMode | null;
    /** The texts and PDFs are open. */
    texts: boolean;
    onlist: (m: ListMode) => void;
    ontexts: () => void;
    onbook: (version: number) => void;
    onfinished: (on: boolean) => void;
    oninstall: (id: number) => void;
    onlook: () => Promise<void>;
    onunlink: (id: number) => void;
    onremove: () => void;
  } = $props();

  const running = $derived(!!jobs.get(work.code));

  const available = $derived(work.installs.filter((i) => !i.missing));
  const files = $derived(audio ? audio.texts.length + audio.pdfs.length : 0);

  function open() {
    if (installId === null) return;
    ui.toast("Opening the folder…");
    api.openFolder(installId).catch((e) => ui.toast(errorText(e), "error"));
  }
</script>

{#snippet folders()}
  <History {work} finished={panel !== "read" || work.playOnly || !book?.versions.length || book.state === "missing"} />
  <h3>Installed at</h3>
  {#each work.installs as i (i.id)}
    <div class="install">
      <div class="path mono">{i.path}</div>
      <div class="row">
        {#if i.missing}<span class="missing">Missing at the last scan</span>{/if}
        <ConfirmButton
          label="Unlink folder"
          question="Unlink? The folder itself isn't touched."
          disabled={running}
          onconfirm={() => onunlink(i.id)}
        />
      </div>
    </div>
  {:else}
    <p class="none">{#if work.playOnly}Nothing to install: DLsite doesn't offer this work as a download.{:else}Not installed. Download this work from DLsite yourself, then scan your library folder in Add works.{/if}</p>
  {/each}

  <div class="remove">
    <ConfirmButton
      label="Remove from library"
      question="Remove this work? Your files aren't touched."
      danger
      disabled={running}
      onconfirm={onremove}
    />
  </div>
{/snippet}

{#if work.playOnly}
  <div class="open-panel">
    <button class="btn primary open" onclick={() => openPlay(work.code)} data-testid="open-play">
      <Icon name="external" size={20} /> Open in DLsite Play
    </button>
    <p class="hint">You own this work, but it only opens in DLsite Play. This opens it in your browser, where you may have to log in.</p>
    <div class="scroll">{@render folders()}</div>
  </div>
{:else if panel === "game"}
  <GamePanel {work} children={folders} />
{:else if panel === "audio"}
  <AudioPanel {work} {audio} {installId} {list} {onlist} {oninstall} {onlook} children={folders} />
{:else if panel === "read"}
  <ReadPanel {work} {audio} {book} {installId} {list} {texts} {onlist} {ontexts} {onbook} {onfinished} {oninstall} {onlook} children={folders} />
{:else}
  <div class="open-panel">
    {#if available.length > 1}
      <select class="input which" aria-label="Folder" value={installId} onchange={(e) => oninstall(Number(e.currentTarget.value))}>
        {#each available as i (i.id)}<option value={i.id}>{i.path.split("/").pop()}</option>{/each}
      </select>
    {/if}
    <button class="btn primary open" disabled={installId === null} onclick={open} data-testid="open-button">
      <Icon name="folder" size={20} /> Open folder
    </button>
    {#if files}
      <button class="btn second" disabled={texts} onclick={ontexts} data-testid="open-texts"><Icon name="book" size={16} /> Text files ({files})</button>
    {/if}
    <p class="hint">Opens the work's folder in your file manager.</p>
    <div class="scroll">{@render folders()}</div>
  </div>
{/if}

<style>
  .open-panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    padding: 22px;
  }
  .open {
    height: 52px;
    font-size: 17px;
    letter-spacing: 0.02em;
  }
  .which,
  .second {
    flex: none;
  }
  .which {
    margin-bottom: 12px;
  }
  .second {
    margin-top: 10px;
  }
  .hint {
    margin: 10px 0 0;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-top: 22px;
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
  .install {
    margin-bottom: 12px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 6px;
  }
  .missing {
    color: #ffb4b4;
    font-size: 12px;
  }
  .remove {
    margin-top: 22px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  .path {
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(10, 14, 22, 0.35);
    word-break: break-all;
  }
  .none {
    margin: 0;
    color: var(--muted);
    line-height: 1.55;
  }
</style>
