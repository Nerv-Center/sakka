<script setup lang="ts">
import { computed } from 'vue'
import { CARD_REGIONS, CARD_SOURCES, CARD_EFFECTS, type CardSlot } from '@/api/client'
import OptionSelect, { type SelectOption } from '@/components/ui/OptionSelect.vue'

const props = defineProps<{ slots: CardSlot[] }>()
const emit = defineEmits<{ 'update:slots': [CardSlot[]] }>()

// Allowlist -> OptionSelect option records. The label IS the value (these are
// developer-facing field names, not prose), so no friendly mapping is needed.
const regionOptions = computed<SelectOption[]>(() =>
  CARD_REGIONS.map(r => ({ value: r, label: r })),
)
const sourceOptions = computed<SelectOption[]>(() =>
  CARD_SOURCES.map(s => ({ value: s, label: s })),
)
// '' = no effect. OptionSelect's clearable also yields '' — both map to "none".
const effectOptions = computed<SelectOption[]>(() => [
  { value: '', label: 'none' },
  ...CARD_EFFECTS.map(e => ({ value: e, label: e })),
])

function updateSlot(index: number, patch: Partial<CardSlot>) {
  const updated = props.slots.map((s, i) => {
    if (i !== index) return { ...s }
    const next = { ...s, ...patch }
    // Normalise: effect '' → remove the key
    if (next.effect === ('' as unknown)) delete next.effect
    return next
  })
  emit('update:slots', updated)
}

function removeSlot(index: number) {
  emit('update:slots', props.slots.filter((_, i) => i !== index))
}

function moveSlot(index: number, dir: -1 | 1) {
  const arr = props.slots.map(s => ({ ...s }))
  const swap = index + dir
  if (swap < 0 || swap >= arr.length) return
  const a = arr[index]!
  const b = arr[swap]!
  arr[index] = b
  arr[swap] = a
  emit('update:slots', arr)
}

function addSlot() {
  emit('update:slots', [...props.slots.map(s => ({ ...s })), { region: 'title' as const, source: 'name' as const }])
}
</script>

<template>
  <div class="flex flex-col gap-1.5">
    <div
      v-for="(slot, i) in slots"
      :key="i"
      data-testid="card-slot"
      class="flex items-center gap-2 px-2.5 py-2 rounded-md border border-admin-border bg-admin-surface"
    >
      <!-- Region: where in the card this content lands -->
      <OptionSelect
        :model-value="slot.region"
        :options="regionOptions"
        size="sm"
        :clearable="false"
        aria-label="Region"
        @update:model-value="updateSlot(i, { region: $event as CardSlot['region'] })"
      />

      <span class="text-[10px] text-admin-muted shrink-0">shows</span>

      <!-- Source: the allowlisted field that fills the region -->
      <OptionSelect
        :model-value="slot.source"
        :options="sourceOptions"
        size="sm"
        :clearable="false"
        aria-label="Source"
        @update:model-value="updateSlot(i, { source: $event as CardSlot['source'] })"
      />

      <!-- Effect: optional curated SVG filter (e.g. goo) -->
      <OptionSelect
        :model-value="slot.effect ?? ''"
        :options="effectOptions"
        size="sm"
        :clearable="false"
        aria-label="Effect"
        @update:model-value="updateSlot(i, { effect: ($event || undefined) as CardSlot['effect'] })"
      />

      <!-- Reorder + remove -->
      <div class="ml-auto flex items-center gap-0.5">
        <button
          type="button"
          class="icon-btn"
          :disabled="i === 0"
          title="Move up"
          aria-label="Move up"
          @click="moveSlot(i, -1)"
        >
          <div class="i-carbon-arrow-up text-sm"></div>
        </button>
        <button
          type="button"
          class="icon-btn"
          :disabled="i === slots.length - 1"
          title="Move down"
          aria-label="Move down"
          @click="moveSlot(i, 1)"
        >
          <div class="i-carbon-arrow-down text-sm"></div>
        </button>
        <button
          type="button"
          class="icon-btn icon-btn-danger"
          title="Remove slot"
          aria-label="Remove slot"
          @click="removeSlot(i)"
        >
          <div class="i-carbon-trash-can text-sm"></div>
        </button>
      </div>
    </div>

    <button
      type="button"
      class="flex items-center justify-center gap-1.5 px-3 py-2 rounded-md border border-dashed border-admin-border text-xs font-medium text-admin-accent bg-admin-accent-soft/40 hover:bg-admin-accent-soft cursor-pointer transition-colors"
      @click="addSlot"
    >
      <div class="i-carbon-add text-sm"></div>
      Add slot
    </button>
  </div>
</template>

<style scoped>
.icon-btn {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--admin-muted);
  border-radius: 6px;
  cursor: pointer;
  transition: color 0.15s, background 0.15s;
}
.icon-btn:hover:not(:disabled) {
  color: var(--admin-fg);
  background: var(--admin-accent-soft);
}
.icon-btn:disabled {
  opacity: 0.35;
  cursor: default;
}
.icon-btn-danger:hover:not(:disabled) {
  color: #dc2626;
  background: #fef2f2;
}
</style>
