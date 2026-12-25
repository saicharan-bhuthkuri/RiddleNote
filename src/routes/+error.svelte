<script lang="ts">
  import { page } from "$app/state";
</script>

<div
  class="rn-error-boundary"
  role="alert"
  style="padding:2rem;display:flex;flex-direction:column;gap:0.75rem;align-items:flex-start;max-width:600px;margin:10vh auto;"
>
  <h1 style="font-size:1.25rem;font-weight:600;margin:0;">Something went wrong</h1>
  <p style="opacity:0.8;margin:0;word-break:break-word;">
    {page.error?.message ?? "An unexpected error occurred in RiddleNote."}
  </p>
  <button
    type="button"
    style="padding:0.5rem 1rem;border-radius:6px;border:1px solid currentColor;background:transparent;cursor:pointer;"
    onclick={() => location.reload()}
  >
    Reload app
  </button>
</div>
