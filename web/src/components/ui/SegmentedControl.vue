<script setup lang="ts">
// A compact segmented control — a horizontal row of mutually-exclusive
// options, one highlighted. Used where a small fixed option set reads better
// as visible buttons than a dropdown (density presets, "apply to" pickers).
// Admin-token styled so it adapts to light/dark.

export interface SegmentOption {
  value: string
  label: string
}

defineProps<{
  modelValue: string
  options: SegmentOption[]
  disabled?: boolean
  ariaLabel?: string
}>()

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
</script>

<template>
  <div class="seg" role="radiogroup" :aria-label="ariaLabel">
    <button
      v-for="opt in options"
      :key="opt.value"
      type="button"
      role="radio"
      :aria-checked="opt.value === modelValue"
      class="seg-btn"
      :class="opt.value === modelValue ? 'seg-btn-active' : ''"
      :disabled="disabled"
      @click="emit('update:modelValue', opt.value)"
    >
      {{ opt.label }}
    </button>
  </div>
</template>

<style scoped>
.seg {
  display: inline-flex;
  border: 1px solid var(--admin-border);
  border-radius: 7px;
  overflow: hidden;
  background: var(--admin-surface);
}
.seg-btn {
  border: none;
  border-right: 1px solid var(--admin-border);
  background: var(--admin-surface);
  color: var(--admin-muted);
  padding: 0.35rem 0.75rem;
  font: inherit;
  font-size: 0.72rem;
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.seg-btn:last-child {
  border-right: none;
}
/* The group clips what overflows it, so the focus ring is drawn inside the segment. */
.seg-btn:focus-visible { outline-offset: -2px; }
.seg-btn:hover:not(:disabled):not(.seg-btn-active) {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}
.seg-btn-active {
  background: var(--admin-accent);
  color: #fff;
  font-weight: 600;
}
/* Inside the accent fill the focus ring takes the text colour for the accent.
   The strong ring setting draws it outside the segment, in the accent. */
.seg-btn-active:focus-visible { outline-color: var(--admin-accent-fg); }
.seg-btn:disabled {
  opacity: 0.5;
  cursor: default;
}
</style>
