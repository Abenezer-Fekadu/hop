<script lang="ts">
  let { label, hint = "", on, onchange }: { label: string; hint?: string; on: boolean; onchange: (on: boolean) => void } = $props();
</script>

<label>
  <span>{label}{#if hint}<small class="soft">{hint}</small>{/if}</span>
  <input type="checkbox" role="switch" checked={on} onchange={(e) => onchange(e.currentTarget.checked)} />
</label>

<style>
  label { display: flex; align-items: center; gap: 16px; min-height: 48px; cursor: pointer; }
  span { flex: 1; }
  small { display: block; font-size: 0.875rem; }
  input {
    appearance: none; position: relative; width: 48px; height: 28px; flex: none; margin: 0; cursor: pointer;
    border-radius: 14px; border: 1px solid var(--soft); background: var(--paper); transition: background 0.18s, border-color 0.18s;
  }
  input::after {
    content: ""; position: absolute; top: 4px; left: 4px; width: 18px; height: 18px; border-radius: 50%;
    background: var(--soft); transition: transform 0.22s cubic-bezier(0.3, 1.5, 0.6, 1), background 0.18s;
  }
  input:checked { background: var(--go); border-color: var(--go); }
  input:checked::after { transform: translateX(20px); background: var(--on-go); }
</style>
