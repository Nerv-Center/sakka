<script setup lang="ts">
import { computed } from 'vue'
import type { EditableToken } from '@/api/client'
import { optionLabel } from '@/utils/option-label'

/** One editable token: the var it drives plus the manifest's declared control. */
export interface ManifestFieldSpec {
  /** CSS var name (bare, no `--`) this token maps to. */
  varName: string
  /** Display label (manifest label, falling back to the token path). */
  label: string
  spec: EditableToken
}

const props = defineProps<{
  field: ManifestFieldSpec
  value: string
  readOnly: boolean
}>()

const emit = defineEmits<{
  update: [name: string, value: string]
  'pick-color': [name: string, event: MouseEvent]
}>()

// --- Range: the manifest min/max/step share the token value's unit (enforced
// by the manifest range-unit contract), so parse leading numbers and reuse the
// value's unit when writing back. ---
const num = (s: string | null | undefined): number => parseFloat(s ?? '') || 0
const unitOf = (s: string): string => s.match(/[a-z%]+$/i)?.[0] ?? ''

const rangeMin = computed(() => num(props.field.spec.min))
const rangeMax = computed(() => num(props.field.spec.max))
const rangeStep = computed(() => num(props.field.spec.step) || 1)
const rangeUnit = computed(() => unitOf(props.value) || unitOf(props.field.spec.max ?? ''))
const rangeNum = computed(() => num(props.value))

// --- Select: a font value is a full stack ("Inter", fallback, …) while the
// options are bare family names. Match (and edit) the leading family, keeping
// the fallback chain intact. Plain selects (weight, density) match verbatim. ---
const isStack = computed(() => props.value.includes(','))
const leadingFamily = computed(() =>
  props.value.split(',')[0]!.trim().replace(/^["']|["']$/g, ''),
)
const selectedOption = computed(() => {
  const opts = props.field.spec.options ?? []
  if (opts.includes(props.value)) return props.value
  const lead = leadingFamily.value.toLowerCase()
  return opts.find(o => o.toLowerCase() === lead) ?? ''
})

function onSelect(e: Event) {
  const choice = (e.target as HTMLSelectElement).value
  if (isStack.value) {
    const rest = props.value.split(',').slice(1).map(s => s.trim())
    const quoted = /\s/.test(choice) ? `"${choice}"` : choice
    emit('update', props.field.varName, [quoted, ...rest].join(', '))
  } else {
    emit('update', props.field.varName, choice)
  }
}

function onRange(e: Event) {
  emit('update', props.field.varName, `${+(e.target as HTMLInputElement).value}${rangeUnit.value}`)
}

function onText(e: Event) {
  emit('update', props.field.varName, (e.target as HTMLInputElement).value)
}
</script>

<template>
  <div class="min-w-48">
    <label class="text-xs text-admin-fg block mb-1" :title="field.label">
      {{ field.label }}
    </label>

    <!-- Select (font family, weight, density, …) -->
    <select
      v-if="field.spec.control === 'select'"
      :value="selectedOption"
      :disabled="readOnly"
      @change="onSelect"
      class="w-48 px-2 py-1.5 text-xs rounded-md border border-admin-border bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
    >
      <option v-for="o in field.spec.options ?? []" :key="o" :value="o">{{ optionLabel(o) }}</option>
    </select>

    <!-- Range slider + numeric entry -->
    <div v-else-if="field.spec.control === 'range'" class="flex items-center gap-2">
      <input
        type="range"
        :min="rangeMin"
        :max="rangeMax"
        :step="rangeStep"
        :value="rangeNum"
        :disabled="readOnly"
        @input="onRange"
        class="w-28 h-1.5 accent-admin-accent"
      >
      <input
        type="text"
        :value="value"
        :disabled="readOnly"
        @change="onText"
        class="w-16 px-1.5 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent text-right disabled:bg-admin-bg disabled:text-admin-muted"
      >
    </div>

    <!-- Colour swatch + hex (colours normally live in the Colours tab; here for completeness) -->
    <div v-else-if="field.spec.control === 'color'" class="flex items-center gap-2">
      <button
        type="button"
        class="w-8 h-8 rounded-md border border-admin-border p-0 shrink-0"
        :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
        :style="{ backgroundColor: value }"
        :disabled="readOnly"
        @click="emit('pick-color', field.varName, $event)"
      ></button>
      <input
        type="text"
        :value="value"
        :disabled="readOnly"
        @change="onText"
        class="w-24 px-2 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
      >
    </div>

    <!-- Text / glyph / fallback -->
    <input
      v-else
      type="text"
      :value="value"
      :disabled="readOnly"
      @change="onText"
      class="w-48 px-2 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
    >
  </div>
</template>
