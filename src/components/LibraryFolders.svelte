<!-- The user's library folders. The app only ever reads them. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { formatDate } from "../lib/format";
  import { ui } from "../lib/stores/ui.svelte";
  import type { LibraryRoot } from "../lib/types";
  import ConfirmButton from "./ConfirmButton.svelte";
  import Icon from "./Icon.svelte";

  let { roots = $bindable([]) }: { roots?: LibraryRoot[] } = $props();

  onMount(() => void run(async () => {}));

  async function run(f: () => Promise<unknown>) {
    try {
      await f();
      roots = await api.listRoots();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
</script>

{#each roots as r (r.id)}
  <div class="root">
    <Icon name="folder" size={16} />
    <span class="path mono">{r.path}</span>
    <span class="hint">{r.lastScanAt ? `Scanned ${formatDate(r.lastScanAt)}` : "Not scanned yet"}</span>
    <ConfirmButton label="Remove" question="Stop scanning it? Its works stay." onconfirm={() => run(() => api.removeRoot(r.id))} />
  </div>
{/each}
<button class="btn small" onclick={() => run(() => api.addRoot())}><Icon name="plus" size={14} /> Add a library folder</button>
<p class="hint">OtakuBox only reads these folders. It never renames, moves or deletes anything in them.</p>

<style>
  .root {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 10px;
  }
  .path {
    flex: 1;
    word-break: break-all;
  }
  p {
    margin: 10px 0 0;
  }
</style>
