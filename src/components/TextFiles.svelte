<!-- A work's texts, shown here, and its PDFs, which open in the system's viewer. -->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, TextFile } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { audio, onreload }: { audio: AudioInfo; onreload: () => Promise<void> } = $props();

  async function run(f: () => Promise<unknown>) {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
      await onreload(); // the list may be out of date
    }
  }

  const ENCODINGS = ["utf-8", "shift_jis", "euc-jp", "utf-16le", "utf-16be"];
  let textAt = $state<number | null>(null);
  let text = $state<TextFile | null>(null);
  async function openText(n: number, encoding: string | null = null) {
    textAt = n;
    if (!encoding) text = null;
    await run(async () => {
      const t = await api.readText(audio.installId, audio.revision, n, encoding);
      if (textAt === n) text = t;
    });
  }
</script>

<div class="files" data-testid="text-files">
  {#each audio.texts as name, n (n)}
    <button class={["file", { on: textAt === n }]} onclick={() => openText(n)}>{name}</button>
  {/each}
  {#each audio.pdfs as name, n (n)}
    <button class="file" onclick={() => run(() => api.openPdf(audio.installId, audio.revision, n))}>{name} <Icon name="external" size={12} /></button>
  {/each}
</div>
{#if text && textAt !== null}
  <div class="text-head">
    <strong>{audio.texts[textAt]}</strong>
    <label>Encoding
      <select class="input" value={text.encoding} onchange={(e) => openText(textAt!, e.currentTarget.value)} data-testid="encoding">
        {#each ENCODINGS as e (e)}<option value={e}>{e}</option>{/each}
      </select>
    </label>
  </div>
  <pre data-testid="text">{text.text}</pre>
  {#if text.cut}<p class="hint">This is only the start: the file is longer than 2 MB.</p>{/if}
{/if}

<style>
  .files {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-bottom: 14px;
  }
  .file {
    padding: 8px 10px;
    border: none;
    border-radius: 8px;
    background: none;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .file:hover,
  .file.on {
    background: rgba(255, 255, 255, 0.07);
  }
  .text-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
  }
  .text-head label {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: 12px;
  }
  .text-head select {
    width: auto;
    min-height: 28px;
    padding: 3px 8px;
  }
  pre {
    margin: 0;
    padding: 16px;
    border-radius: 10px;
    background: rgba(10, 14, 22, 0.45);
    font-family: var(--font);
    font-size: 14px;
    line-height: 1.8;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
