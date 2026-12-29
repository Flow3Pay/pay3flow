<script lang="ts">
  export let checked: boolean;
</script>

<span class="iosSwitch" class:iosSwitchOn={checked} aria-hidden="true"><i></i></span>

<style>
  .iosSwitch { display: inline-flex; width: 34px; height: 20px; flex: 0 0 34px; align-items: center; padding: 2px; border-radius: 999px; background: #a5a5a5; transition: background 180ms ease; }
  .iosSwitch i { width: 16px; height: 16px; border-radius: 50%; background: white; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.22); transition: transform 180ms ease; }
  .iosSwitchOn { background: var(--color-accent); }
  .iosSwitchOn i { transform: translateX(14px); }
  @media (prefers-reduced-motion: reduce) { .iosSwitch, .iosSwitch i { transition: none; } }
</style>
