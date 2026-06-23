<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'

// Size panel — aspect-ratio + density presets, never a fixed width/height.
// Emits a structured `CardDimensions` the page composes into a managed CSS
// block on save (so it never clobbers the hand-written Style CSS). A fixed
// rem card can't flex with the grid; shape (ratio) + density (a min-width
// floor) give the same control while staying responsive.

export type DensityKey = 'compact' | 'comfortable' | 'spacious'

export interface CardDimensions {
  /** Aspect-ratio numerator (media width units). */
  ratioW: number
  /** Aspect-ratio denominator (media height units). */
  ratioH: number
  /** Grid column floor — Compact / Comfortable / Spacious. */
  density: DensityKey
}

const props = defineProps<{ modelValue: CardDimensions }>()
const emit = defineEmits<{ 'update:modelValue': [CardDimensions] }>()

const { t } = useI18n()

interface RatioPreset {
  key: string
  name: string
  w: number
  h: number
  /** Tailwind-ish dimensions for the preview swatch. */
  box: { w: number; h: number }
}

const PRESETS = computed<RatioPreset[]>(() => [
  { key: 'square', name: t('cards.cardDimensions.presetSquare'), w: 1, h: 1, box: { w: 42, h: 42 } },
  { key: 'landscape', name: t('cards.cardDimensions.presetLandscape'), w: 16, h: 9, box: { w: 54, h: 32 } },
  { key: 'portrait', name: t('cards.cardDimensions.presetPortrait'), w: 3, h: 4, box: { w: 32, h: 46 } },
])

// Custom is a view-only mode (not stored in CardDimensions): when the user
// explicitly opens Custom we show its inputs even if the current ratio happens
// to match a preset. On load it derives from the ratio — a non-preset ratio
// opens in Custom automatically; picking a preset clears the flag.
const forceCustom = ref(false)

// The preset (if any) the current ratio matches.
const matchedPresetKey = computed(() => {
  const { ratioW, ratioH } = props.modelValue
  return PRESETS.value.find(p => p.w === ratioW && p.h === ratioH)?.key ?? null
})

const isCustom = computed(() => forceCustom.value || matchedPresetKey.value === null)

// Which tile shows the highlight: a matched preset, unless Custom is forced.
const activePresetKey = computed(() => (isCustom.value ? 'custom' : matchedPresetKey.value))

// When the stored ratio matches no preset (e.g. loaded a 21:9 card), open in
// Custom so the inputs are visible without an extra click.
watch(matchedPresetKey, (k) => { if (k === null) forceCustom.value = true }, { immediate: true })

function pickPreset(p: RatioPreset) {
  forceCustom.value = false
  emit('update:modelValue', { ...props.modelValue, ratioW: p.w, ratioH: p.h })
}

function enableCustom() {
  // Reveal the W:H inputs, seeded from the current ratio.
  forceCustom.value = true
}

function setRatioW(v: number) {
  emit('update:modelValue', { ...props.modelValue, ratioW: Math.max(1, Math.round(v) || 1) })
}
function setRatioH(v: number) {
  emit('update:modelValue', { ...props.modelValue, ratioH: Math.max(1, Math.round(v) || 1) })
}

function setDensity(d: string) {
  emit('update:modelValue', { ...props.modelValue, density: d as DensityKey })
}

const DENSITY_OPTIONS = computed(() => [
  { value: 'compact', label: t('cards.cardDimensions.densityCompact') },
  { value: 'comfortable', label: t('cards.cardDimensions.densityComfortable') },
  { value: 'spacious', label: t('cards.cardDimensions.densitySpacious') },
])

const DENSITY_HINT = computed<Record<DensityKey, string>>(() => ({
  compact: t('cards.cardDimensions.hintCompact'),
  comfortable: t('cards.cardDimensions.hintComfortable'),
  spacious: t('cards.cardDimensions.hintSpacious'),
}))
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- Shape (aspect ratio) -->
    <div>
      <div class="sec-lab">{{ t('cards.cardDimensions.shapeLabel') }}</div>
      <div class="grid grid-cols-3 gap-2">
        <button
          v-for="p in PRESETS"
          :key="p.key"
          type="button"
          class="ar"
          :class="{ 'ar-on': activePresetKey === p.key }"
          @click="pickPreset(p)"
        >
          <div class="ar-box" :style="{ width: p.box.w + 'px', height: p.box.h + 'px' }"></div>
          <div class="ar-nm">{{ p.name }}</div>
          <div class="ar-rt">{{ p.w }} : {{ p.h }}</div>
        </button>
        <!-- Custom tile -->
        <button
          type="button"
          class="ar"
          :class="{ 'ar-on': isCustom }"
          @click="enableCustom"
        >
          <div class="ar-box ar-box-custom"><div class="i-carbon-edit text-base"></div></div>
          <div class="ar-nm">{{ t('cards.cardDimensions.presetCustom') }}</div>
          <div class="ar-rt">W : H</div>
        </button>
      </div>

      <!-- Custom ratio inputs (revealed when Custom is active) -->
      <div v-if="isCustom" class="custom-row">
        <label class="custom-field">
          <span class="custom-cap">W</span>
          <input
            type="number"
            min="1"
            :value="modelValue.ratioW"
            :aria-label="t('cards.cardDimensions.ariaRatioWidth')"
            @input="setRatioW(+($event.target as HTMLInputElement).value)"
          >
        </label>
        <span class="custom-colon">:</span>
        <label class="custom-field">
          <span class="custom-cap">H</span>
          <input
            type="number"
            min="1"
            :value="modelValue.ratioH"
            :aria-label="t('cards.cardDimensions.ariaRatioHeight')"
            @input="setRatioH(+($event.target as HTMLInputElement).value)"
          >
        </label>
      </div>
    </div>

    <!-- Density -->
    <div>
      <div class="sec-lab">{{ t('cards.cardDimensions.densityLabel') }}</div>
      <SegmentedControl
        :model-value="modelValue.density"
        :options="DENSITY_OPTIONS"
        :aria-label="t('cards.cardDimensions.ariaDensity')"
        @update:model-value="setDensity"
      />
      <p class="density-hint">
        <b>{{ DENSITY_OPTIONS.find(o => o.value === modelValue.density)?.label }}</b>
        = {{ DENSITY_HINT[modelValue.density] }}. {{ t('cards.cardDimensions.densityFloorPrefix') }}
        <b>{{ t('cards.cardDimensions.densityFloorTerm') }}</b>{{ t('cards.cardDimensions.densityFloorSuffix') }}
      </p>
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
  margin-bottom: 0.6rem;
}
.ar {
  border: 1.5px solid var(--admin-border);
  border-radius: 9px;
  padding: 0.65rem 0.5rem;
  cursor: pointer;
  text-align: center;
  background: var(--admin-surface);
  display: flex;
  flex-direction: column;
  align-items: center;
  transition: border-color 0.12s, box-shadow 0.12s;
}
.ar:hover {
  border-color: var(--admin-accent);
}
.ar-on {
  border-color: var(--admin-accent);
  box-shadow: 0 0 0 1px var(--admin-accent);
}
.ar-box {
  margin: 0 auto 7px;
  background: linear-gradient(135deg, var(--admin-accent), color-mix(in srgb, var(--admin-accent) 55%, #888)); /* theme-token-allow: decorative gradient stop */
  border-radius: 4px;
}
.ar-box-custom {
  width: 42px;
  height: 42px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--admin-bg);
  border: 1px dashed var(--admin-border);
  color: var(--admin-muted);
}
.ar-nm {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--admin-fg);
}
.ar-on .ar-nm {
  color: var(--admin-accent);
}
.ar-rt {
  font-size: 9.5px;
  color: var(--admin-muted);
  font-family: var(--admin-mono, ui-monospace, monospace);
}
.custom-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-top: 0.7rem;
}
.custom-field {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}
.custom-cap {
  font-size: 11px;
  color: var(--admin-muted);
  font-weight: 600;
}
.custom-field input {
  width: 56px;
  padding: 0.3rem 0.45rem;
  font-size: 12px;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  background: var(--admin-surface);
  color: var(--admin-fg);
  outline: none;
}
.custom-field input:focus {
  border-color: var(--admin-accent);
}
.custom-colon {
  color: var(--admin-muted);
  font-weight: 600;
}
.density-hint {
  font-size: 11px;
  color: var(--admin-muted);
  margin-top: 0.55rem;
  line-height: 1.45;
}
.density-hint b {
  color: var(--admin-fg);
}
</style>
