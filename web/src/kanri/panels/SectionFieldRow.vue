<script setup lang="ts">
/**
 * One labeled field row in the sections editor: label placement per control
 * kind (galleries/pickers stack, booleans trail their toggle), the control via
 * FieldRenderer, and the schema's one-line hint underneath. Extracted so the
 * grouped and ungrouped renderings share one row.
 */
import FieldRenderer from '@/components/FieldRenderer.vue'

interface FieldDef {
  name: string
  label: string
  field_type: string
  default?: unknown
  options?: string[]
  control?: string
  hint?: string
}

const props = defineProps<{ field: FieldDef; value: unknown; theme: string }>()
const emit = defineEmits<{ (e: 'update', v: string | number | boolean): void }>()

const stacked = ['section_style', 'hero_style', 'hero_decorator', 'card_style', 'preset']
const isStacked = () => stacked.includes(props.field.field_type)
</script>

<template>
  <div class="field" :class="{ 'field-style': isStacked(), 'field-number': field.field_type === 'number' }">
    <span v-if="field.field_type !== 'boolean'" class="field-label">{{ field.label }}</span>
    <FieldRenderer
      :field="field"
      :value="value"
      :theme="theme"
      @update="emit('update', $event)"
    />
    <span v-if="field.field_type === 'boolean'" class="field-label">{{ field.label }}</span>
    <p v-if="field.hint" class="field-hint">{{ field.hint }}</p>
  </div>
</template>

<style scoped>
.field { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; min-width: 0; }
/* Stacked galleries must not inherit the inline fields' wrapping. A wrapping
 * column makes intrinsic grid/aspect-ratio sizing inflate the cards' height. */
.field-style { flex-basis: 100%; flex-direction: column; flex-wrap: nowrap; align-items: stretch; gap: 5px; }
.field-number { flex-basis: 100%; flex-direction: column; flex-wrap: nowrap; align-items: flex-start; }
.field-number :deep(.num-stepper) { width: min(100%, 12rem); }
.field-label { font-size: 11px; color: var(--admin-muted); }
.field-hint { flex-basis: 100%; margin: 0; font-size: 10.5px; line-height: 1.4; color: var(--admin-muted); }
.field :deep(.field-input) {
  width: 64px; padding: 3px 6px; font-size: 12px; text-align: right;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none;
}
.field :deep(.field-input):focus { border-color: var(--admin-accent); }
.field :deep(select.field-input) { width: auto; text-align: left; }
.field :deep(textarea) {
  width: 100%; padding: 4px 6px; font-size: 12px; font-family: inherit;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none; box-sizing: border-box;
}
</style>
