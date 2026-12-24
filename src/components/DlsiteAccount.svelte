<!-- Settings: the optional DLsite login and the purchase sync. -->
<script lang="ts">
  import { account } from "../lib/stores/account.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";

  const s = $derived(account.status);
  const last = $derived(s?.lastSync);
  const time = $derived(last ? new Date(last.at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : "");
</script>

{#if s}
  <p class="hint">
    Optional: OtakuBox can read the list of works you bought. You log in on DLsite's own page, in its own window. OtakuBox
    never sees your password and only keeps the session cookies, in your system keyring.
  </p>
  {#if s.expired}
    <p class="error-box" data-testid="account-state">Your DLsite login has expired. Log in again to sync your purchases.</p>
  {:else}
    <p class="state" data-testid="account-state">
      {s.loggedIn ? `Logged in${s.kept === "memory" ? ", until you close OtakuBox" : ""}.` : "Not logged in."}
    </p>
  {/if}
  {#if s.keyringError}<p class="error-box">Problem with the system keyring: {s.keyringError}.</p>{/if}

  <div class="row">
    {#if s.loggedIn && !s.expired}
      <button class="btn primary" disabled={s.running} onclick={account.sync} data-testid="sync">
        {s.running ? "Syncing…" : "Sync purchases"}
      </button>
    {/if}
    <button class={["btn", { primary: !s.loggedIn || s.expired }]} onclick={account.logIn} data-testid="log-in">
      {s.loginOpen ? "Show login window" : s.loggedIn ? "Log in again" : "Log in"}
    </button>
    {#if s.loginOpen}
      <button class="btn" onclick={account.checkLogin} data-testid="check-login">Check again</button>
    {/if}
    {#if s.loggedIn}
      <ConfirmButton label="Log out" question="Delete the stored login? Your library stays as it is." onconfirm={account.logOut} />
    {/if}
  </div>
  {#if s.message}<p class="message" role="status" data-testid="account-message">{s.message}</p>{/if}

  {#if last}
    <div class="last" data-testid="last-sync">
      <p>
        Last sync {time}: {last.purchases} purchase{last.purchases === 1 ? "" : "s"}, {last.new} new.
        {#if last.missing}DLsite returned no details for {last.missing}.{/if}
        {#if last.unsupported}{last.unsupported} with a code OtakuBox doesn't support.{/if}
      </p>
      {#if last.lostPlayOnly.length}
        <p class="error-box" data-testid="lost-play-only">
          {last.lostPlayOnly.length} no longer marked Play-only, because DLsite's purchase details changed:
          <span class="mono">{last.lostPlayOnly.join(", ")}</span>
        </p>
      {/if}
      {#if s.toReview}
        <button class="btn small" onclick={() => (ui.page = "add")} data-testid="review">Review {s.toReview} purchase{s.toReview === 1 ? "" : "s"}</button>
      {/if}
    </div>
  {/if}
{/if}

<style>
  p {
    margin: 0;
  }
  .state {
    margin: 14px 0 12px;
    color: var(--text-strong);
    font-weight: 600;
  }
  .error-box {
    margin: 12px 0;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
  }
  .message {
    margin-top: 14px;
  }
  .last {
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .last .btn {
    margin-top: 10px;
  }
</style>
