<!-- A button that asks once, in place, before it acts. -->
<script lang="ts">
  let {
    label,
    question,
    onconfirm,
    danger = false,
    disabled = false,
  }: { label: string; question: string; onconfirm: () => void; danger?: boolean; disabled?: boolean } = $props();
  let asking = $state(false);
</script>

{#if asking}
  <span class="ask">
    <span class="q">{question}</span>
    <button class={["btn", "small", danger ? "danger" : "primary"]} onclick={() => ((asking = false), onconfirm())}>Yes</button>
    <button class="btn small" onclick={() => (asking = false)}>Cancel</button>
  </span>
{:else}
  <button class={["btn", "small", { "danger-ghost": danger }]} {disabled} onclick={() => (asking = true)}>{label}</button>
{/if}

<style>
  .ask {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .q {
    font-size: 12.5px;
  }
</style>
