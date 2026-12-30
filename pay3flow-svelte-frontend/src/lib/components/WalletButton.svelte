<script lang="ts">
  import { hotkey, type HotkeyOptions } from "$lib/shortcuts";

  let {
    label,
    onclick,
    button = $bindable(),
    disabled = false,
    grouped = false,
    expanded,
    controls = "wallet-connections",
    shortcut = "",
  }: {
    label: string;
    onclick: () => void;
    button?: HTMLButtonElement;
    disabled?: boolean;
    grouped?: boolean;
    expanded?: boolean;
    controls?: string | null;
    shortcut?: HotkeyOptions;
  } = $props();
</script>

<button
  type="button"
  class="walletToggle"
  class:grouped
  bind:this={button}
  {disabled}
  {onclick}
  aria-label={label}
  aria-haspopup="dialog"
  aria-expanded={expanded}
  aria-controls={controls ?? undefined}
  use:hotkey={shortcut}
>
  <img src="/icons/ui/wallet-connect.svg" width="18" height="18" alt="" />
  <span>{label}</span>
</button>

<style>
  .walletToggle {
    display: flex;
    min-height: 38px;
    align-items: center;
    gap: 7px;
    padding: 0 10px;
    border: 1px solid var(--color-border);
    border-radius: 9px;
    background: var(--color-panel);
    color: var(--color-text);
    font: inherit;
    font-size: 12px;
    font-weight: 750;
    white-space: nowrap;
    cursor: pointer;
    transition: background .16s ease;
  }
  .walletToggle.grouped { min-height: 36px; border: 0; border-radius: 0; background: transparent; }
  .walletToggle:hover:not(:disabled) { background: var(--color-accent-soft); }
  .walletToggle:disabled { opacity: .6; cursor: not-allowed; }
  img { flex: 0 0 auto; object-fit: contain; filter: brightness(0); }
  :global(html[data-theme="dark"]) img { filter: brightness(0) invert(1); }
  @media (max-width: 640px), (pointer: coarse) {
    .walletToggle { min-height: 46px; }
    .walletToggle.grouped { min-height: 44px; }
  }
  @media (max-width: 640px) {
    .grouped span { display: none; }
    .walletToggle.grouped { min-width: 44px; justify-content: center; padding: 0 8px; }
  }
</style>
