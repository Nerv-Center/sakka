<script setup lang="ts">
import { useId } from 'vue'

withDefaults(defineProps<{
  label: string
  hint?: string
  hideLabel?: boolean
  /** 'row': label and hint on the left, control in a fixed right column, as in SettingRow. */
  layout?: 'stacked' | 'row'
}>(), { layout: 'stacked' })

// Programmatic label association. Non-breaking for the many existing
// prop-less usages (`<FormField label="X"><input /></FormField>`) — the
// label just gains a `for` pointing at nothing until a consumer opts in via
// the scoped slot (`#default="{ id }"` -> `:id="id"` on its own control).
const id = useId()
</script>

<template>
  <div v-if="layout === 'row'" class="form-field form-field--row">
    <div class="form-field__text">
      <label :for="id" :class="hideLabel ? 'sr-only' : 'block text-[13.5px] text-admin-fg'">
        {{ label }}
        <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
      </label>
      <div v-if="hint" class="text-xs text-admin-muted">{{ hint }}</div>
    </div>
    <div class="form-field__control">
      <slot :id="id" />
    </div>
  </div>
  <div v-else>
    <label :for="id" :class="hideLabel ? 'sr-only' : 'block text-xs text-admin-muted mb-1'">
      {{ label }}
      <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
    </label>
    <slot :id="id" />
    <div v-if="hint" class="text-[10px] text-admin-muted mt-0.5">{{ hint }}</div>
  </div>
</template>

<style scoped>
.form-field--row {
  container-name: form-field;
  container-type: inline-size;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
  gap: 1rem;
  align-items: center;
  padding: 0.75rem 0;
}
.form-field--row + .form-field--row {
  border-top: 1px solid var(--admin-border);
}
.form-field__control > :deep(*) { max-width: 100%; }

/* Same width as SettingRow: stack when the space left for the row is narrow. */
@container form-field (max-width: 36rem) {
  .form-field__text,
  .form-field__control { grid-column: 1 / -1; }
}
</style>
