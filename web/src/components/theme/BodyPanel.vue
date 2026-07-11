<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { classifyValue } from '@/utils/css-vars'
import { CARD_REGISTRY, getCardsByBase, suggestCard } from 'sakka-cards'
import type { CardStyleId, CardMeta } from 'sakka-cards'
import type { BgEffect } from './BackgroundPanel.vue'

const { t } = useI18n()

// Intentional body-context SUBSET of the canonical map in BgEffectControls.vue
// (no `sky`, and lava carries no custom colors) — this panel deliberately offers
// fewer effects/knobs. Do NOT "sync" it to the canonical map: that would make the
// body's lava suddenly carry custom colors this panel has no controls for.
const EFFECT_DEFAULTS: Record<string, Partial<BgEffect>> = {
  none: {},
  starfield: { stars: 600, drift: 'left', speed: 'normal', shooting: true, parallax: true, invertColors: false },
  topographic: { speed: 3, density: 20, colorScheme: 'white' },
  camouflage: { scheme: 0 },
  lava: { speed: 5, chroma: 0, scheme: 0 },
  prism: { glow: 8, beamInterval: 4, strictValidation: true },
  mondrian: { speed: 5, cardStyle: 'glass' },
  grain: { grain: 40, grainSize: 1, speed: 'normal', colorMode: 'mono', vignette: 0, flicker: 0, brightnessGrain: 'off' },
  pappi: { mode: 'dark' },
}

export interface Preset {
  name: string
  description: string
  effect: string
  card: CardStyleId
  /** Preview gradient/color for the preset card */
  previewBg: string
}

/** Derived from CARD_REGISTRY pairedEffect + a "Clean" fallback */
const PRESETS = computed((): Preset[] => [
  { name: t('theme.bodyPanel.presetNightSky'), description: t('theme.bodyPanel.presetNightSkyDesc'), effect: 'starfield', card: 'glass-default', previewBg: 'linear-gradient(to bottom, #010308, #0c2538)' },
  { name: t('theme.bodyPanel.presetTopographic'), description: t('theme.bodyPanel.presetTopographicDesc'), effect: 'topographic', card: 'glass-default', previewBg: 'linear-gradient(to bottom, #0a1a0f, #2d5a3e)' },
  { name: t('theme.bodyPanel.presetFilmGrain'), description: t('theme.bodyPanel.presetFilmGrainDesc'), effect: 'grain', card: 'glass-frosted', previewBg: '#1c1c1c' },
  { name: t('theme.bodyPanel.presetMondrian'), description: t('theme.bodyPanel.presetMondrianDesc'), effect: 'mondrian', card: 'solid-mondrian', previewBg: '#f5f0e8' },
  { name: t('theme.bodyPanel.presetPappi'), description: t('theme.bodyPanel.presetPappiDesc'), effect: 'pappi', card: 'sketch-pappi', previewBg: '#1a1625' },
  { name: t('theme.bodyPanel.presetPrism'), description: t('theme.bodyPanel.presetPrismDesc'), effect: 'prism', card: 'rounded-prism', previewBg: 'linear-gradient(135deg, #0a0a1a, #1a1a3a)' },
  { name: t('theme.bodyPanel.presetLava'), description: t('theme.bodyPanel.presetLavaDesc'), effect: 'lava', card: 'rounded-lava', previewBg: 'linear-gradient(135deg, #1a0a2e, #2d1b4e)' },
  { name: t('theme.bodyPanel.presetClean'), description: t('theme.bodyPanel.presetCleanDesc'), effect: 'none', card: 'glass-minimal', previewBg: '#fafafa' },
])

const props = defineProps<{
  contentBg: string
  contentRadius: string
  /** Resolved --bg color (hex) for fallback display when contentBg is var(--bg) */
  resolvedBg?: string
  readOnly?: boolean
  originalContentBg?: string
  /** Whether we're editing auth pages (login/register/invite) */
  authMode?: boolean
  /** Current card style for auth pages */
  cardStyle?: string
  /** Current background effect name (for preset detection + suggestions) */
  bgEffect?: string
}>()

const emit = defineEmits<{
  'update:contentBg': [value: string]
  'update:contentRadius': [value: string]
  'update:cardStyle': [value: string]
  'update:bgEffect': [value: BgEffect]
}>()

// --- Preset / Custom mode ---
const presetMode = ref<'presets' | 'custom'>('presets')

/** Detect if the current effect + card matches a preset */
const activePreset = computed(() =>
  PRESETS.value.find(p => p.effect === (props.bgEffect ?? 'none') && p.card === props.cardStyle) ?? null,
)

/** Suggested card for the current effect */
const suggestedCard = computed(() => {
  if (!props.bgEffect || props.bgEffect === 'none') return null
  return suggestCard(props.bgEffect) ?? null
})

function applyPreset(preset: Preset) {
  if (props.readOnly) return
  emit('update:cardStyle', preset.card)
  emit('update:bgEffect', { effect: preset.effect, ...EFFECT_DEFAULTS[preset.effect] ?? {} })
}

const cardGroups = computed(() => [
  { label: 'Glass', cards: getCardsByBase('glass') },
  { label: 'Rounded', cards: getCardsByBase('rounded') },
  { label: 'Solid', cards: getCardsByBase('solid') },
  { label: 'Sketch', cards: getCardsByBase('sketch') },
])

const showPicker = ref(false)

const isTransparent = computed(() =>
  props.contentBg === 'transparent'
)

const isRounded = computed(() =>
  props.contentRadius !== '0' && props.contentRadius !== '0px'
)

/** Resolve var(--bg) references to actual displayable hex color */
const displayColor = computed(() => {
  const v = props.contentBg
  if (v.startsWith('var(')) return props.resolvedBg ?? '#fafafa'
  return v
})

const isChanged = computed(() =>
  props.originalContentBg != null && props.contentBg !== props.originalContentBg
)

function onPickerChange(c: string | { hex: string; hex8?: string }) {
  const hex = typeof c === 'string' ? c
    : c.hex8 ? c.hex8.slice(0, 7)
    : c.hex
  if (hex && classifyValue(hex) === 'color') {
    emit('update:contentBg', hex)
  }
}

function toggleTransparent() {
  if (isTransparent.value) {
    emit('update:contentBg', props.originalContentBg ?? 'var(--bg)')
  } else {
    emit('update:contentBg', 'transparent')
  }
}

function toggleRounded() {
  emit('update:contentRadius', isRounded.value ? '0' : 'var(--radius)')
}

function reset() {
  if (props.originalContentBg != null) {
    emit('update:contentBg', props.originalContentBg)
  }
}
</script>

<template>
  <div class="body-panel">
    <!-- Card + effect pairing (auth pages only) -->
    <div v-if="authMode" class="bp-field">
      <label class="bp-label">{{ t('theme.bodyPanel.cardEffect') }}</label>

      <!-- Presets / Custom toggle -->
      <div class="bp-mode-toggle">
        <button
          class="bp-mode-btn"
          :class="{ 'bp-mode-active': presetMode === 'presets' }"
          @click="presetMode = 'presets'"
        >{{ t('theme.bodyPanel.presets') }}</button>
        <button
          class="bp-mode-btn"
          :class="{ 'bp-mode-active': presetMode === 'custom' }"
          @click="presetMode = 'custom'"
        >{{ t('theme.bodyPanel.custom') }}</button>
      </div>

      <!-- Preset grid -->
      <div v-if="presetMode === 'presets'" class="bp-preset-grid">
        <button
          v-for="preset in PRESETS"
          :key="preset.effect + preset.card"
          class="bp-preset"
          :class="{ 'bp-preset-active': activePreset?.effect === preset.effect && activePreset?.card === preset.card }"
          :disabled="readOnly"
          :title="preset.description"
          @click="applyPreset(preset)"
        >
          <div class="bp-preset-preview" :style="{ background: preset.previewBg }">
            <div class="bp-preset-mini-card"></div>
          </div>
          <div class="bp-preset-info">
            <span class="bp-preset-name">{{ preset.name }}</span>
            <span class="bp-preset-desc">{{ preset.description }}</span>
          </div>
        </button>
      </div>

      <!-- Custom mode: independent effect + card -->
      <template v-if="presetMode === 'custom'">
        <label class="bp-sublabel">{{ t('theme.bodyPanel.bgEffect') }}</label>
        <select
          :value="bgEffect ?? 'none'"
          :disabled="readOnly"
          class="bp-select"
          @change="emit('update:bgEffect', { effect: ($event.target as HTMLSelectElement).value, ...EFFECT_DEFAULTS[($event.target as HTMLSelectElement).value] ?? {} })"
        >
          <option value="none">{{ t('theme.bodyPanel.effectNone') }}</option>
          <option value="starfield">{{ t('theme.bodyPanel.effectStarfield') }}</option>
          <option value="topographic">{{ t('theme.bodyPanel.effectTopographic') }}</option>
          <option value="camouflage">{{ t('theme.bodyPanel.effectCamouflage') }}</option>
          <option value="lava">{{ t('theme.bodyPanel.effectLava') }}</option>
          <option value="prism">{{ t('theme.bodyPanel.effectPrism') }}</option>
          <option value="mondrian">{{ t('theme.bodyPanel.effectMondrian') }}</option>
          <option value="grain">{{ t('theme.bodyPanel.effectFilmGrain') }}</option>
          <option value="pappi">{{ t('theme.bodyPanel.effectPappi') }}</option>
        </select>

        <label class="bp-sublabel">{{ t('theme.bodyPanel.cardStyle') }}</label>
        <div class="bp-card-grid">
          <button
            v-for="card in CARD_REGISTRY"
            :key="card.id"
            class="bp-card-option"
            :class="{ 'bp-card-active': cardStyle === card.id }"
            :disabled="readOnly"
            :title="card.description"
            @click="emit('update:cardStyle', card.id)"
          >
            <div class="bp-card-option-row">
              <span class="bp-card-name">{{ card.name }}</span>
              <span
                v-if="suggestedCard?.id === card.id"
                class="bp-suggest-badge"
              >{{ t('theme.bodyPanel.paired') }}</span>
            </div>
            <span class="bp-card-base">{{ card.base }}</span>
          </button>
        </div>
      </template>
    </div>

    <!-- Transparent toggle -->
    <div class="bp-field">
      <div class="bp-label-row">
        <label class="bp-label">{{ t('theme.bodyPanel.showBgThrough') }}</label>
        <button
          v-if="isChanged"
          class="bp-reset"
          :title="t('theme.bodyPanel.resetToSaved')"
          @click="reset"
        >
          <div class="i-carbon-undo text-xs"></div>
        </button>
      </div>
      <p class="bp-hint">
        {{ t('theme.bodyPanel.bgThroughHint') }}
      </p>
      <label class="bp-toggle">
        <input
          type="checkbox"
          :checked="isTransparent"
          :disabled="readOnly"
          class="accent-admin-accent"
          @change="toggleTransparent"
        >
        <span>{{ isTransparent ? t('theme.bodyPanel.transparent') : t('theme.bodyPanel.opaque') }}</span>
      </label>
    </div>

    <!-- Rounded edges -->
    <div v-if="!isTransparent" class="bp-field">
      <label class="bp-toggle">
        <input
          type="checkbox"
          :checked="isRounded"
          :disabled="readOnly"
          class="accent-admin-accent"
          @change="toggleRounded"
        >
        <span>{{ t('theme.bodyPanel.roundedEdges') }}</span>
      </label>
    </div>

    <!-- Color picker (only when opaque) -->
    <div v-if="!isTransparent" class="bp-field">
      <label class="bp-label">{{ t('theme.bodyPanel.contentBg') }}</label>
      <div class="flex items-center gap-2">
        <button
          class="bp-swatch"
          :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
          :style="{ backgroundColor: displayColor }"
          @click="showPicker = !showPicker"
        ></button>
        <input
          type="text"
          :value="displayColor"
          :disabled="readOnly"
          class="bp-hex"
          @change="emit('update:contentBg', ($event.target as HTMLInputElement).value)"
        >
      </div>
      <div v-if="showPicker && !readOnly" class="mt-2">
        <ChromePicker
          :model-value="displayColor"
          @update:model-value="onPickerChange"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.body-panel {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.bp-field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.bp-label-row {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}

.bp-label {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--admin-fg);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bp-hint {
  font-size: 0.6rem;
  color: var(--admin-muted);
  line-height: 1.4;
  margin-bottom: 0.15rem;
}

.bp-toggle {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.75rem;
  color: var(--admin-fg);
  cursor: pointer;
}

.bp-swatch {
  width: 2rem;
  height: 2rem;
  border-radius: 6px;
  border: 1px solid var(--admin-border);
  padding: 0;
  shrink: 0;
}

.bp-hex {
  width: 6rem;
  padding: 0.3rem 0.5rem;
  font-size: 0.7rem;
  font-family: monospace;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.bp-hex:focus { border-color: var(--admin-accent); }
.bp-hex:disabled { background: var(--admin-bg); color: var(--admin-muted); }

.bp-reset {
  color: var(--admin-border);
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.15rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.bp-reset:hover { color: var(--admin-accent); }

.bp-card-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.35rem;
}

.bp-card-option {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.1rem;
  padding: 0.4rem 0.5rem;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  background: var(--admin-surface);
  cursor: pointer;
  transition: all 0.15s;
  text-align: left;
}
.bp-card-option:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.bp-card-option:disabled { opacity: 0.5; cursor: not-allowed; }

.bp-card-active {
  border-color: var(--admin-accent);
  background: var(--admin-accent-soft);
}

.bp-card-name {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--admin-fg);
}
.bp-card-active .bp-card-name { color: var(--admin-accent); }

.bp-card-base {
  font-size: 0.55rem;
  color: var(--admin-muted);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bp-card-option-row {
  display: flex;
  align-items: center;
  gap: 0.3rem;
}

/* ── Mode toggle ── */
.bp-mode-toggle {
  display: flex;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
  margin-bottom: 0.5rem;
}
.bp-mode-btn {
  flex: 1;
  padding: 0.4rem 0.25rem;
  font-size: 0.62rem;
  font-weight: 500;
  border: none;
  cursor: pointer;
  background: var(--admin-surface);
  color: var(--admin-muted);
  text-align: center;
  transition: all 0.15s;
}
.bp-mode-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.bp-mode-active { background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 600; }

/* ── Preset grid ── */
.bp-preset-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.5rem;
}

.bp-preset {
  border: 1px solid var(--admin-border);
  border-radius: 8px;
  cursor: pointer;
  transition: all 0.15s;
  overflow: hidden;
  background: var(--admin-surface);
  text-align: left;
  padding: 0;
}
.bp-preset:hover { border-color: var(--admin-accent); transform: translateY(-1px); box-shadow: 0 2px 8px rgba(0,0,0,0.06); }
.bp-preset:disabled { opacity: 0.5; cursor: not-allowed; transform: none; box-shadow: none; }
.bp-preset-active { border-color: var(--admin-accent); background: var(--admin-accent-soft); }

.bp-preset-preview {
  height: 52px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.bp-preset-mini-card {
  width: 32px;
  height: 40px;
  border-radius: 4px;
  border: 1px solid rgba(255,255,255,0.2);
  background: rgba(255,255,255,0.08);
}

.bp-preset-info {
  padding: 0.3rem 0.4rem;
}
.bp-preset-name {
  font-size: 0.62rem;
  font-weight: 600;
  color: var(--admin-fg);
  display: block;
}
.bp-preset-desc {
  font-size: 0.48rem;
  color: var(--admin-muted);
  line-height: 1.3;
}

/* ── Suggestion badge ── */
.bp-suggest-badge {
  font-size: 0.45rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 0.1rem 0.35rem;
  border-radius: 3px;
  background: #fef3c7;
  color: #92400e;
  display: inline-flex;
  align-items: center;
  gap: 0.15rem;
  flex-shrink: 0;
}
.bp-suggest-badge::before {
  content: '';
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: #f59e0b;
}

/* ── Custom mode controls ── */
.bp-sublabel {
  font-size: 0.62rem;
  color: var(--admin-muted);
  display: block;
  margin-bottom: 0.25rem;
  margin-top: 0.35rem;
}

.bp-select {
  width: 100%;
  padding: 0.35rem 0.5rem;
  font-size: 0.7rem;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
  margin-bottom: 0.35rem;
}
.bp-select:focus { border-color: var(--admin-accent); }
</style>
