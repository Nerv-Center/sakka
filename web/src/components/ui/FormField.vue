<script setup lang="ts">
import { useId } from 'vue'

withDefaults(defineProps<{
  label: string
  hint?: string
  hideLabel?: boolean
  /** 'row': label and hint on the left, control in a right column up to 320px wide, as in SettingRow. */
  layout?: 'stacked' | 'row'
  /** Shows the hint as an error: danger colour, announced when it appears. */
  invalid?: boolean
}>(), { layout: 'stacked' })

// Programmatic label association. Non-breaking for the many existing
// prop-less usages (`<FormField label="X"><input /></FormField>`) — the
// label just gains a `for` pointing at nothing until a consumer opts in via
// the scoped slot (`#default="{ id }"` -> `:id="id"` on its own control).
const id = useId()
const hintId = `${id}-hint`
// For a control whose name must also carry its value, such as a select
// trigger: aria-labelledby takes the label and the value together.
const labelId = `${id}-label`
</script>

<template>
  <div v-if="layout === 'row'" class="form-field form-field--row">
    <div class="form-field__text">
      <label :id="labelId" :for="id" :class="hideLabel ? 'sr-only' : 'block text-[13.5px] text-admin-fg'">
        {{ label }}
        <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
      </label>
      <div v-if="hint" :id="hintId" :role="invalid ? 'alert' : undefined" class="text-xs" :class="invalid ? 'text-admin-danger-text' : 'text-admin-muted'">{{ hint }}</div>
    </div>
    <div class="form-field__control">
      <slot :id="id" :hint-id="hintId" :label-id="labelId" />
    </div>
  </div>
  <div v-else>
    <label :id="labelId" :for="id" :class="hideLabel ? 'sr-only' : 'block text-xs text-admin-muted mb-1'">
      {{ label }}
      <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
    </label>
    <slot :id="id" :hint-id="hintId" :label-id="labelId" />
    <div v-if="hint" :id="hintId" :role="invalid ? 'alert' : undefined" class="text-[10px] mt-0.5" :class="invalid ? 'text-admin-danger-text' : 'text-admin-muted'">{{ hint }}</div>
  </div>
</template>

<style scoped>
.form-field--row {
  container-name: form-field;
  container-type: inline-size;
  display: grid;
  /* The control column can shrink: a stacked row spans both columns, and a
     fixed 320px track would hold the row at 336px on a phone. */
  grid-template-columns: minmax(0, 1fr) minmax(0, 320px);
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
