<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { CARD_EFFECTS, type CardSlot, type CardEffectName } from '@/api/client'
import { regionBadge, sourceLabel } from './cardFriendly'

// Effects panel — pick a premade effect (an SVG filter you can't hand-write)
// and see it on the card. "Apply to:" chooses which zone receives it; the
// chosen zone's `effect` is set on the slots array, so the live preview
// updates. Effects are curated (CARD_EFFECTS); None clears the zone's effect.

const props = defineProps<{ slots: CardSlot[] }>()
const emit = defineEmits<{ 'update:slots': [CardSlot[]] }>()

// Which zone the gallery applies to. Defaults to the first slot that already
// carries an effect, else the first slot.
const applyIndex = ref(0)
watch(() => props.slots, (slots) => {
  if (applyIndex.value >= slots.length) applyIndex.value = Math.max(0, slots.length - 1)
}, { immediate: true })

const targetSlot = computed<CardSlot | undefined>(() => props.slots[applyIndex.value])
const currentEffect = computed<CardEffectName | ''>(() => targetSlot.value?.effect ?? '')

// Friendly per-effect presentation (swatch class + display name).
interface FxTile { value: CardEffectName | ''; name: string; swatch: string }
const TILES = computed<FxTile[]>(() => [
  { value: '', name: 'None', swatch: 'fx-none' },
  ...CARD_EFFECTS.map(e => ({
    value: e,
    name: e.charAt(0).toUpperCase() + e.slice(1),
    swatch: `fx-${e}`,
  })),
])

function applyEffect(value: CardEffectName | '') {
  const updated = props.slots.map((s, i) => {
    if (i !== applyIndex.value) return { ...s }
    const next = { ...s }
    if (value) next.effect = value
    else delete next.effect
    return next
  })
  emit('update:slots', updated)
}

function zoneLabel(slot: CardSlot): string {
  return `${regionBadge(slot.region)} · ${sourceLabel(slot.source)}`
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <template v-if="slots.length">
      <div class="sec-lab">Effect for the {{ targetSlot ? regionBadge(targetSlot.region) : '' }} zone</div>

      <!-- Gallery -->
      <div class="grid grid-cols-3 gap-2.5">
        <button
          v-for="tile in TILES"
          :key="tile.value || 'none'"
          type="button"
          class="fx"
          :class="{ 'fx-on': currentEffect === tile.value }"
          @click="applyEffect(tile.value)"
        >
          <div class="fx-sw" :class="tile.swatch">{{ tile.value ? tile.name : 'Aa' }}</div>
          <div class="fx-nm">
            {{ tile.name }}
            <span v-if="currentEffect === tile.value && tile.value" class="fx-chip">on</span>
          </div>
        </button>
      </div>

      <!-- Apply-to zone selector -->
      <div class="applyrow">
        <span class="apply-lab">Apply to:</span>
        <div class="seg">
          <button
            v-for="(slot, i) in slots"
            :key="i"
            type="button"
            class="seg-btn"
            :class="{ 'seg-btn-active': applyIndex === i }"
            @click="applyIndex = i"
          >
            {{ zoneLabel(slot) }}
          </button>
        </div>
      </div>

      <div class="fx-note">
        <div class="i-carbon-view text-base text-admin-accent shrink-0 mt-px"></div>
        <span>
          Selecting an effect updates the preview immediately — the zone takes on
          the curated SVG filter.
        </span>
      </div>
    </template>

    <div v-else class="text-xs text-admin-muted leading-relaxed">
      Add a zone in <span class="font-medium text-admin-fg">Structure</span> first,
      then apply an effect to it here.
    </div>
  </div>
</template>

<style scoped>
.sec-lab {
  font-size: 11px;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--admin-muted);
  font-weight: 650;
}
.fx {
  border: 1.5px solid var(--admin-border);
  border-radius: 9px;
  overflow: hidden;
  cursor: pointer;
  background: var(--admin-surface);
  padding: 0;
  transition: border-color 0.12s, box-shadow 0.12s;
}
.fx:hover {
  border-color: var(--admin-accent);
}
.fx-on {
  border-color: var(--admin-accent);
  box-shadow: 0 0 0 1px var(--admin-accent);
}
.fx-sw {
  height: 54px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: #fff;
  font-weight: 700;
  font-size: 12px;
}
.fx-goo {
  background: radial-gradient(circle at 35% 40%, #ff7a59, #7c3aed);
}
.fx-none {
  background: var(--admin-bg);
  color: var(--admin-muted);
}
.fx-nm {
  font-size: 11px;
  font-weight: 600;
  color: var(--admin-fg);
  padding: 6px 8px;
  display: flex;
  align-items: center;
  gap: 5px;
}
.fx-chip {
  margin-left: auto;
  font-size: 8.5px;
  font-weight: 700;
  text-transform: uppercase;
  color: var(--admin-accent);
  background: var(--admin-accent-soft);
  padding: 1px 6px;
  border-radius: 999px;
}
.applyrow {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
  font-size: 11.5px;
  color: var(--admin-muted);
}
.apply-lab {
  flex-shrink: 0;
}
.seg {
  display: inline-flex;
  border: 1px solid var(--admin-border);
  border-radius: 7px;
  overflow: hidden;
  background: var(--admin-surface);
  flex-wrap: wrap;
}
.seg-btn {
  border: none;
  border-right: 1px solid var(--admin-border);
  background: var(--admin-surface);
  color: var(--admin-muted);
  padding: 0.3rem 0.6rem;
  font: inherit;
  font-size: 0.68rem;
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.seg-btn:last-child {
  border-right: none;
}
.seg-btn:hover:not(.seg-btn-active) {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}
.seg-btn-active {
  background: var(--admin-accent);
  color: #fff;
  font-weight: 600;
}
.fx-note {
  display: flex;
  gap: 0.5rem;
  align-items: flex-start;
  padding: 0.6rem 0.7rem;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-left: 3px solid var(--admin-accent);
  border-radius: 8px;
  font-size: 11.5px;
  color: var(--admin-muted);
}
</style>
