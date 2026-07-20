<script setup lang="ts" generic="S extends { region: CardRegion; source: EditorSource; effect?: CardEffectName | null }">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { CARD_EFFECTS, CARD_SOURCES, type CardRegion, type CardEffectName } from '@/api/client'
import { regionBadge, type EditorSource } from './cardFriendly'
import SegmentedControl, { type SegmentOption } from '@/components/ui/SegmentedControl.vue'

// Effects panel — pick a premade effect (an SVG filter you can't hand-write)
// and see it on the card/section. "Apply to:" chooses which zone receives it;
// the chosen zone's `effect` is set on the slots array, so the live preview
// updates. Effects are curated (CARD_EFFECTS); None clears the zone's effect.
//
// Generic over the slot type `S` so the emitted array matches the parent's slot
// type exactly (CardSlot[] for cards, SectionSlot[] for sections) — the same
// reuse the structure editor uses. Effects are source-agnostic (the same SVG
// filter set applies to either), so `sources` is accepted for a uniform
// editing-component contract but does not change the gallery.

const props = withDefaults(defineProps<{
  slots: S[]
  /** The source allowlist of the editor hosting this panel. Accepted so the two
   *  editing components share one prop contract; effects don't branch on it. */
  sources?: readonly EditorSource[]
}>(), {
  sources: () => CARD_SOURCES,
})
const emit = defineEmits<{ 'update:slots': [S[]] }>()

const { t } = useI18n()

// Which zone the gallery applies to.
const applyIndex = ref(0)
// Reset the target whenever zones are added or removed: their indices shift, so
// keeping applyIndex would silently point it at a DIFFERENT zone than the one
// the author last chose. (Editing a slot's source doesn't change the count, so
// the target is preserved there — only the length is watched.)
watch(() => props.slots.length, () => { applyIndex.value = 0 })

const targetSlot = computed<S | undefined>(() => props.slots[applyIndex.value])
const currentEffect = computed<CardEffectName | ''>(() => targetSlot.value?.effect ?? '')

// Zones as segmented-control options. The control is string-keyed, so the value
// is the index; the label is the short region badge (the heading already names
// the selected zone in full).
const applyOptions = computed<SegmentOption[]>(() =>
  props.slots.map((slot, i) => ({ value: String(i), label: regionBadge(slot.region) })),
)

// Friendly per-effect presentation (swatch class + display name).
interface FxTile { value: CardEffectName | ''; name: string; swatch: string }
const TILES = computed<FxTile[]>(() => [
  { value: '', name: t('cards.cardEffects.none'), swatch: 'fx-none' },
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
  }) as S[]
  emit('update:slots', updated)
}

</script>

<template>
  <div class="flex flex-col gap-3">
    <template v-if="slots.length">
      <div class="sec-lab">{{ t('cards.cardEffects.effectForZone', { zone: targetSlot ? regionBadge(targetSlot.region) : '' }) }}</div>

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
            <span v-if="currentEffect === tile.value && tile.value" class="fx-chip">{{ t('cards.cardEffects.chipOn') }}</span>
          </div>
        </button>
      </div>

      <!-- Apply-to zone selector -->
      <div class="applyrow">
        <span class="apply-lab">{{ t('cards.cardEffects.applyTo') }}</span>
        <SegmentedControl
          :model-value="String(applyIndex)"
          :options="applyOptions"
          :aria-label="t('cards.cardEffects.ariaApplyEffect')"
          @update:model-value="v => applyIndex = Number(v)"
        />
      </div>

      <div class="fx-note">
        <div class="i-carbon-view text-base text-admin-accent shrink-0 mt-px"></div>
        <span>{{ t('cards.cardEffects.previewNote') }}</span>
      </div>
    </template>

    <div v-else class="text-xs text-admin-muted leading-relaxed">
      {{ t('cards.cardEffects.emptyPrefix') }}<span class="font-medium text-admin-fg">{{ t('cards.cardEffects.emptyStructureLink') }}</span>{{ t('cards.cardEffects.emptySuffix') }}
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
