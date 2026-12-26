<i class="spinner" aria-hidden="true"></i>

<style>
  .spinner { display: block; width: var(--spinner-size, 12px); height: var(--spinner-size, 12px); flex: 0 0 auto; border: 2px solid var(--spinner-track, var(--color-border-strong)); border-top-color: var(--color-good-ink); border-radius: 50%; animation: spin .7s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
</style>
