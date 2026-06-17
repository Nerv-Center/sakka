<script setup lang="ts">
import { ref, onBeforeUnmount } from 'vue'
import { CARD_REGIONS, type CardSlot, type CardRegion, type CardSource } from '@/api/client'
import {
  regionBadge, regionDesc, sourceLabel, sourcesForRegion, REGION_SOURCES,
} from './cardFriendly'

// The card's structure as a vertical stack of zone cards (top → bottom = the
// slot order). Each zone wears a friendly region badge + the plain-language
// name of what it shows; clicking a zone selects it and reveals an inline
// pill row to change its source. No raw region/source enum is shown to a user
// — the allowlist stays the safety gate, but the UI speaks prose.

const props = defineProps<{
  slots: CardSlot[]
  /** The slot index currently selected (for inline config + preview overlay). */
  selected: number | null
}>()

const emit = defineEmits<{
  'update:slots': [CardSlot[]]
  'update:selected': [number | null]
}>()

// "Add a zone" palette open state. Adding a region seeds the zone with that
// region's sensible default source.
const addOpen = ref(false)
const addWrapEl = ref<HTMLElement | null>(null)

function selectZone(index: number) {
  emit('update:selected', props.selected === index ? null : index)
}

function handleZoneKeydown(e: KeyboardEvent, index: number) {
  if (e.key === 'Enter') {
    selectZone(index)
  } else if (e.key === ' ') {
    e.preventDefault() // prevent page scroll
    selectZone(index)
  }
}

// Outside-click dismissal for the add-zone palette.
// Pattern matches OptionSelect.vue: document mousedown listener added on open,
// removed on close and onBeforeUnmount.
function handleAddPaletteOutsideClick(e: MouseEvent) {
  if (addWrapEl.value && !addWrapEl.value.contains(e.target as Node)) {
    closeAddPalette()
  }
}

function openAddPalette() {
  addOpen.value = true
  document.addEventListener('mousedown', handleAddPaletteOutsideClick)
}

function closeAddPalette() {
  addOpen.value = false
  document.removeEventListener('mousedown', handleAddPaletteOutsideClick)
}

function toggleAddPalette() {
  if (addOpen.value) {
    closeAddPalette()
  } else {
    openAddPalette()
  }
}

function handleAddPaletteKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    closeAddPalette()
  }
}

onBeforeUnmount(() => {
  document.removeEventListener('mousedown', handleAddPaletteOutsideClick)
})

function setSource(index: number, source: CardSource) {
  const updated = props.slots.map((s, i) => (i === index ? { ...s, source } : { ...s }))
  emit('update:slots', updated)
}

function removeSlot(index: number) {
  emit('update:slots', props.slots.filter((_, i) => i !== index))
  // Keep selection coherent after a removal.
  if (props.selected === index) emit('update:selected', null)
  else if (props.selected !== null && props.selected > index) emit('update:selected', props.selected - 1)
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
  if (props.selected === index) emit('update:selected', swap)
  else if (props.selected === swap) emit('update:selected', index)
}

function addZone(region: CardRegion) {
  const source = REGION_SOURCES[region]?.[0] ?? 'name'
  const next: CardSlot = { region, source }
  emit('update:slots', [...props.slots.map(s => ({ ...s })), next])
  emit('update:selected', props.slots.length) // select the new (last) zone
  addOpen.value = false
}
</script>

<template>
  <div class="flex flex-col gap-2">
    <div
      v-for="(slot, i) in slots"
      :key="i"
      data-testid="card-slot"
      class="zone"
      :class="{ 'zone-sel': selected === i }"
      role="button"
      tabindex="0"
      :aria-pressed="selected === i"
      @click="selectZone(i)"
      @keydown="handleZoneKeydown($event, i)"
    >
      <!-- Header row: badge + friendly name + reorder/remove grip -->
      <div class="flex items-center gap-2">
        <span class="zbadge">{{ regionBadge(slot.region) }}</span>
        <span class="zname">{{ sourceLabel(slot.source) }}</span>
        <div class="ml-auto flex items-center gap-0.5" @click.stop>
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
            title="Remove zone"
            aria-label="Remove zone"
            @click="removeSlot(i)"
          >
            <div class="i-carbon-trash-can text-sm"></div>
          </button>
        </div>
      </div>
      <div class="zdesc">{{ regionDesc(slot.region) }}</div>

      <!-- Inline config: pick what the zone shows (plain-language pills) -->
      <div v-if="selected === i" class="zconfig" @click.stop>
        <div class="zconfig-lab">This zone shows</div>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="src in sourcesForRegion(slot.region, slot.source)"
            :key="src"
            type="button"
            class="pill"
            :class="{ 'pill-on': slot.source === src }"
            @click="setSource(i, src)"
          >
            {{ sourceLabel(src) }}
          </button>
        </div>
      </div>
    </div>

    <!-- Add a zone: a dashed tile that opens a small region palette -->
    <div ref="addWrapEl" class="relative" @keydown="handleAddPaletteKeydown">
      <button
        type="button"
        class="zone-add"
        :aria-expanded="addOpen"
        @click="toggleAddPalette"
      >
        <div class="i-carbon-add text-sm"></div>
        Add a zone
      </button>
      <div v-if="addOpen" class="add-palette" @click.stop>
        <button
          v-for="region in CARD_REGIONS"
          :key="region"
          type="button"
          class="add-opt"
          @click="addZone(region)"
        >
          <span class="zbadge">{{ regionBadge(region) }}</span>
          <span class="add-opt-desc">{{ regionDesc(region) }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.zone {
  border: 1px solid var(--admin-border);
  border-radius: 9px;
  background: var(--admin-surface);
  padding: 0.6rem 0.7rem;
  cursor: pointer;
  transition: border-color 0.12s, box-shadow 0.12s;
}
.zone:hover {
  border-color: var(--admin-accent);
}
.zone-sel {
  border-color: var(--admin-accent);
  box-shadow: 0 0 0 1px var(--admin-accent);
}
.zbadge {
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--admin-muted);
  background: var(--admin-bg);
  border-radius: 5px;
  padding: 2px 7px;
  flex-shrink: 0;
}
.zname {
  font-size: 13px;
  font-weight: 600;
  color: var(--admin-fg);
}
.zdesc {
  font-size: 11.5px;
  color: var(--admin-muted);
  margin-top: 3px;
}
.zconfig {
  margin-top: 0.6rem;
  padding-top: 0.6rem;
  border-top: 1px dashed var(--admin-border);
}
.zconfig-lab {
  font-size: 10.5px;
  color: var(--admin-muted);
  font-weight: 600;
  margin-bottom: 6px;
}
.pill {
  font-size: 11px;
  padding: 3px 9px;
  border: 1px solid var(--admin-border);
  border-radius: 999px;
  background: var(--admin-surface);
  color: var(--admin-muted);
  cursor: pointer;
  transition: background 0.12s, color 0.12s, border-color 0.12s;
}
.pill:hover {
  border-color: var(--admin-accent);
  color: var(--admin-fg);
}
.pill-on {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
  color: var(--admin-accent);
  font-weight: 600;
}
.zone-add {
  width: 100%;
  border: 1px dashed var(--admin-border);
  border-radius: 9px;
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
  font-weight: 600;
  font-size: 12.5px;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0.65rem;
  transition: background 0.12s;
}
.zone-add:hover {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
}
.add-palette {
  position: absolute;
  left: 0;
  right: 0;
  top: calc(100% + 4px);
  z-index: 20;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 9px;
  padding: 0.35rem;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.12);
  max-height: 240px;
  overflow-y: auto;
}
.add-opt {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.4rem 0.5rem;
  border: none;
  background: transparent;
  border-radius: 6px;
  cursor: pointer;
  text-align: left;
  transition: background 0.12s;
}
.add-opt:hover {
  background: var(--admin-accent-soft);
}
.add-opt-desc {
  font-size: 11.5px;
  color: var(--admin-muted);
}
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
