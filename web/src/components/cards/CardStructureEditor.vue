<script setup lang="ts">
import { CARD_REGIONS, CARD_SOURCES, CARD_EFFECTS, type CardSlot } from '@/api/client'

const props = defineProps<{ slots: CardSlot[] }>()
const emit = defineEmits<{ 'update:slots': [CardSlot[]] }>()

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
  <div class="card-structure-editor">
    <div
      v-for="(slot, i) in slots"
      :key="i"
      data-testid="card-slot"
      class="slot-row"
    >
      <select
        :value="slot.region"
        aria-label="Region"
        @change="updateSlot(i, { region: ($event.target as HTMLSelectElement).value as CardSlot['region'] })"
      >
        <option v-for="r in CARD_REGIONS" :key="r" :value="r">{{ r }}</option>
      </select>

      <select
        :value="slot.source"
        aria-label="Source"
        @change="updateSlot(i, { source: ($event.target as HTMLSelectElement).value as CardSlot['source'] })"
      >
        <option v-for="s in CARD_SOURCES" :key="s" :value="s">{{ s }}</option>
      </select>

      <select
        :value="slot.effect ?? ''"
        aria-label="Effect"
        @change="updateSlot(i, { effect: (($event.target as HTMLSelectElement).value || undefined) as CardSlot['effect'] })"
      >
        <option value="">none</option>
        <option v-for="e in CARD_EFFECTS" :key="e" :value="e">{{ e }}</option>
      </select>

      <button type="button" :disabled="i === 0" @click="moveSlot(i, -1)">up</button>
      <button type="button" :disabled="i === slots.length - 1" @click="moveSlot(i, 1)">down</button>
      <button type="button" @click="removeSlot(i)">remove</button>
    </div>

    <button type="button" class="add-slot" @click="addSlot">Add slot</button>
  </div>
</template>

<style scoped>
.card-structure-editor { display: flex; flex-direction: column; gap: 0.5rem; }
.slot-row { display: flex; gap: 0.5rem; align-items: center; flex-wrap: wrap; }
</style>
