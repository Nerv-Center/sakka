<script lang="ts">
/**
 * Pure helpers declared in a normal <script> block. Vue SFC supports
 * combining a plain <script> with <script setup> specifically to expose
 * named exports (docs: "usage alongside normal script") — so
 * BackgroundPanel.test.ts can import and exercise these directly instead of
 * duplicating their logic in the test file.
 */

// Re-exported so existing importers (BodyPanel, useThemePageScope, tests) keep
// resolving BgEffect and BgMode from BackgroundPanel after the effect controls
// were split into BgEffectControls.
export type { BgEffect } from './BgEffectControls.vue'
export type BgMode = 'solid' | 'gradient' | 'image' | 'effect'

/** Reconstruct a displayable URL for a stored backdrop media value. Mirrors
 * the coverUrl.ts convention: absolute/rooted values pass through unchanged
 * (e.g. an S3-backed media backend emits a full URL), bare relative
 * filenames (the local media backend's stored form) get /media/ prefixed. */
export function backdropSrc(value: string): string {
  return /^(https?:|\/)/.test(value) ? value : `/media/${value}`
}

/** Height grammar the reader honors: 1-4 digit integer or decimal, unit
 * vh/px/rem, lowercase, non-zero. */
const BACKDROP_HEIGHT_RE = /^\d{1,4}(\.\d+)?(vh|px|rem)$/

export function isValidBackdropHeight(value: string): boolean {
  return BACKDROP_HEIGHT_RE.test(value) && parseFloat(value) > 0
}
</script>

<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'
import GradientEditor from './GradientEditor.vue'
import type { GradientStop } from './GradientEditor.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { DEFAULT_BACKDROP, type BackdropConfig } from '@/composables/useThemePageScope'
import { mediaFilename } from '@/utils/mediaPath'
import BgEffectControls from './BgEffectControls.vue'
import type { BgEffect } from './BgEffectControls.vue'
import type { BgSizePreset, BgPosition, BgRepeat, BgAttachment, BlendMode } from '@/types/decoration'
import { BG_POSITIONS, BLEND_MODES } from '@/types/decoration'

const { t } = useI18n()

const CSS_BG_PRESETS = [
  { name: 'Night Sky', value: 'linear-gradient(to bottom, #010308 0%, #020510 20%, #06101e 65%, #0a1e30 92%, #0c2538 100%)' },
  { name: 'Sunset', value: 'linear-gradient(to bottom, #0f0c29, #302b63, #24243e)' },
  { name: 'Ocean', value: 'linear-gradient(135deg, #0c3547, #1a5276, #2980b9)' },
  { name: 'Forest', value: 'linear-gradient(to bottom, #0a1a0f, #1a3a2a, #2d5a3e)' },
  { name: 'Warm', value: 'linear-gradient(135deg, #2c1810, #4a2520, #6b3a30)' },
  { name: 'Dots', value: 'radial-gradient(circle, rgba(255,255,255,0.05) 1px, transparent 1px)' },
  { name: 'Grid', value: 'linear-gradient(rgba(255,255,255,0.03) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.03) 1px, transparent 1px)' },
]

const props = defineProps<{
  bgColor: string
  bgImage: string
  bgEffect: BgEffect
  bgSize: string
  bgPosition: string
  bgRepeat: string
  bgAttachment: string
  bgOpacity: string
  bgBlend: string
  bgFilm: string
  bgCrush: number
  readOnly?: boolean
  originalBgColor?: string
  originalBgImage?: string
  // Token mode: solid/gradient/image edit file CSS vars (bg, bg-image, bg-*),
  // which a token theme has no file for. Only the effect section — a page-scope
  // setting, not a CSS var — is shown.
  tokenMode?: boolean
  /** Page-top artwork that bleeds into the page (per-scope, like the effect). */
  backdrop?: BackdropConfig | null
}>()

const emit = defineEmits<{
  'update:bgColor': [value: string]
  'update:bgImage': [value: string]
  'update:bgEffect': [value: BgEffect]
  'update:bgProp': [name: string, value: string]
  'update:backdrop': [value: BackdropConfig | null]
}>()

// ── Film filter mapping ──

const FILM_FILTERS: Record<string, string> = {
  none: 'none',
  bw: 'grayscale(1) contrast(1.1)',
  desaturated: 'grayscale(0.6) contrast(1.1)',
  warm: 'grayscale(0.5) sepia(0.3) contrast(1.1)',
  cool: 'grayscale(0.5) saturate(1.2) hue-rotate(10deg) contrast(1.05)',
  faded: 'grayscale(0.4) contrast(0.85) brightness(1.1)',
}

const activeFilmMode = computed(() => {
  const val = props.bgFilm
  // Reverse lookup: find which mode matches the stored CSS filter
  for (const [mode, filter] of Object.entries(FILM_FILTERS)) {
    if (filter === val) return mode
  }
  return 'none'
})

function buildFilterString(filmMode: string, crush: number): string {
  const parts: string[] = []
  const filmFilter = FILM_FILTERS[filmMode] ?? 'none'
  if (filmFilter !== 'none') parts.push(filmFilter)
  if (crush > 0) {
    // Crush blacks: increase contrast and reduce brightness to clip shadows
    const factor = 1 + crush / 100
    const brightness = 1 - crush / 400
    parts.push(`contrast(${factor.toFixed(2)}) brightness(${brightness.toFixed(2)})`)
  }
  return parts.length ? parts.join(' ') : 'none'
}

function handleFilmChange(mode: string) {
  const filter = buildFilterString(mode, props.bgCrush)
  emit('update:bgProp', 'bg-film', filter)
}

function handleCrushChange(value: number) {
  const filter = buildFilterString(activeFilmMode.value, value)
  emit('update:bgProp', 'bg-film', filter)
  emit('update:bgProp', 'bg-crush', String(value))
}

// --- Mode detection from current state ---
function detectMode(): BgMode {
  // Token mode edits only the effect (solid/gradient/image are file CSS vars).
  if (props.tokenMode) return 'effect'
  if (props.bgEffect.effect !== 'none') return 'effect'
  if (props.bgImage && props.bgImage !== 'none') {
    if (props.bgImage.startsWith('url(')) return 'image'
    return 'gradient'
  }
  return 'solid'
}

const activeMode = ref<BgMode>(detectMode())

// --- Gradient state ---
const gradientDirection = ref('to bottom')
const gradientStops = ref<GradientStop[]>([
  { color: '#020510', position: 0 },
  { color: '#0c2538', position: 100 },
])

const gradientPreview = computed(() => {
  const stops = gradientStops.value
    .map(s => `${s.color} ${s.position}%`)
    .join(', ')
  return `linear-gradient(${gradientDirection.value}, ${stops})`
})

// --- Color picker ---
const showColorPicker = ref(false)

// --- Backdrop ---
function patchBackdrop(patch: Partial<BackdropConfig>) {
  emit('update:backdrop', { ...DEFAULT_BACKDROP, ...(props.backdrop ?? {}), ...patch })
}

const backdropHeightInvalid = ref(false)

/** Commits on every keystroke (not just change/blur) so a valid value lands
 * even when Save is triggered without the field losing focus first (a
 * keyboard save, or a platform that doesn't focus buttons on mousedown).
 * Invalid/incomplete text is left uncommitted — never fought mid-keystroke —
 * and @blur below cleans up any leftover invalid text once editing is done. */
function onBackdropHeightInput(e: Event) {
  const raw = (e.target as HTMLInputElement).value
  if (isValidBackdropHeight(raw)) {
    backdropHeightInvalid.value = false
    patchBackdrop({ height: raw })
  } else {
    backdropHeightInvalid.value = true
  }
}

function onBackdropHeightBlur(e: Event) {
  const input = e.target as HTMLInputElement
  if (!isValidBackdropHeight(input.value)) {
    input.value = props.backdrop?.height ?? DEFAULT_BACKDROP.height
    backdropHeightInvalid.value = false
  }
}

// --- Media picker ---
// One modal serves every slot (backdrop image, backdrop video, wallpaper);
// this target discriminates which slot routes the eventual @select result —
// the same single-picker/named-target shape as useColorPicker's openPicker.
type MediaPickTarget = 'backdrop-image' | 'backdrop-video' | 'wallpaper'
const mediaPickTarget = ref<MediaPickTarget | null>(null)

// --- Layer mode toggle ---
const layerMode = ref(false) // false = single (classic), true = layer (additive)

// --- Mode switching ---
function setMode(mode: BgMode) {
  if (mode === activeMode.value) return

  // Tab switching is just navigation — clearing happens on activation (see clearOthers)

  activeMode.value = mode
}

// --- Single mode: clear other tabs when activating something ---
function clearOthers(activating: BgMode) {
  if (layerMode.value) return // layer mode: never auto-clear
  if (activating === 'effect') {
    if (props.bgImage !== 'none') emit('update:bgImage', 'none')
  } else if (activating === 'image' || activating === 'gradient') {
    if (props.bgEffect.effect !== 'none') emit('update:bgEffect', { effect: 'none' })
    // image and gradient share bgImage, so switching between them is handled by the emit itself
  }
  // solid never clears anything — it's always present
}

// --- Clear functions per tab ---
function clearGradient() {
  emit('update:bgImage', 'none')
}

function clearEffect() {
  emit('update:bgEffect', { effect: 'none' })
}

function clearFilmFilter() {
  emit('update:bgProp', 'bg-film', 'none')
  emit('update:bgProp', 'bg-crush', '0')
}

// Which modes are currently "live" (have non-default state applied)?
// Multiple can be active simultaneously (e.g. image + effect).
const liveModes = computed<Set<BgMode>>(() => {
  const active = new Set<BgMode>()
  active.add('solid') // solid bg color is always present
  if (props.bgImage && props.bgImage !== 'none') {
    if (props.bgImage.startsWith('url(')) active.add('image')
    else active.add('gradient')
  }
  if (props.bgEffect.effect !== 'none') active.add('effect')
  return active
})

// Can this mode's clear button be used? Disabled if it's the last active non-solid layer.
function canClear(mode: BgMode): boolean {
  if (!liveModes.value.has(mode)) return false
  // Count non-solid active modes
  const nonSolid = [...liveModes.value].filter(m => m !== 'solid')
  return nonSolid.length > 1 || !layerMode.value
}

function applyGradient() {
  clearOthers('gradient')
  emit('update:bgImage', gradientPreview.value)
}

function applyPreset(value: string) {
  clearOthers('gradient')
  emit('update:bgImage', value)
}

function onMediaPicked(url: string) {
  const target = mediaPickTarget.value
  mediaPickTarget.value = null
  if (target === 'wallpaper') {
    clearOthers('image')
    emit('update:bgImage', `url(${url})`)
  } else if (target === 'backdrop-image') {
    // Stored values are media-relative (the reader prefixes /media/).
    patchBackdrop({ image: mediaFilename(url) })
  } else if (target === 'backdrop-video') {
    patchBackdrop({ video: mediaFilename(url) })
  }
}

// BgEffectControls owns the dropdown and per-effect params; it emits a fully
// reset payload on a fresh selection and an in-place patch on param tweaks. When
// a new (non-none) effect is selected, clear conflicting layers in single mode.
function onEffectUpdate(next: BgEffect) {
  if (next.effect !== props.bgEffect.effect && next.effect !== 'none') {
    clearOthers('effect')
  }
  emit('update:bgEffect', next)
}

function clearImage() {
  emit('update:bgImage', 'none')
}

// Extract wallpaper URL for display
const wallpaperUrl = computed(() => {
  const m = props.bgImage.match(/^url\((.+)\)$/)
  return m ? m[1] : ''
})

// --- Image control helpers ---
const hasImage = computed(() => props.bgImage.startsWith('url('))

const bgOpacityNum = computed(() => {
  const v = parseFloat(props.bgOpacity)
  return isNaN(v) ? 1 : v
})

const ALL_MODES = computed((): { key: BgMode; label: string; icon: string }[] => [
  { key: 'solid', label: t('theme.backgroundPanel.modeSolid'), icon: 'i-carbon-color-palette' },
  { key: 'gradient', label: t('theme.backgroundPanel.modeGradient'), icon: 'i-carbon-gradient' },
  { key: 'image', label: t('theme.backgroundPanel.modeImage'), icon: 'i-carbon-image' },
  { key: 'effect', label: t('theme.backgroundPanel.modeEffect'), icon: 'i-sakka-effects' },
])

// Token mode exposes only the effect; the colour/gradient/image modes write
// file-level CSS vars a token theme has no stylesheet for.
const MODES = computed(() =>
  props.tokenMode ? ALL_MODES.value.filter(m => m.key === 'effect') : ALL_MODES.value,
)
</script>

<template>
  <div class="bg-panel">
    <!-- Toolbar — single/layer toggle only matters when colour layers exist -->
    <div v-if="!tokenMode" class="bg-toolbar">
      <button
        class="bg-toolbar-btn"
        :class="{ 'bg-toolbar-active': layerMode }"
        :title="layerMode ? t('theme.backgroundPanel.layerModeTitle') : t('theme.backgroundPanel.singleModeTitle')"
        @click="layerMode = !layerMode"
      >
        <div class="i-carbon-layers" style="font-size:11px;"></div>
        <span>{{ layerMode ? t('theme.backgroundPanel.layerMode') : t('theme.backgroundPanel.singleMode') }}</span>
      </button>
    </div>

    <!-- Mode selector -->
    <div class="bg-modes" :style="{ gridTemplateColumns: `repeat(${MODES.length}, 1fr)` }">
      <button
        v-for="m in MODES"
        :key="m.key"
        class="bg-mode-btn"
        :class="{ 'bg-mode-active': activeMode === m.key }"
        :disabled="readOnly"
        @click="setMode(m.key)"
      >
        <div class="bg-mode-icon-wrap">
          <div :class="m.icon" class="text-sm"></div>
          <span v-if="liveModes.has(m.key)" class="bg-mode-live" :title="t('theme.backgroundPanel.active')"></span>
        </div>
        <span>{{ m.label }}</span>
      </button>
    </div>

    <!-- Solid color -->
    <div v-if="activeMode === 'solid'" class="bg-section">
      <label class="bg-label">{{ t('theme.backgroundPanel.bgColor') }}</label>
      <div class="flex items-center gap-2">
        <button
          class="w-8 h-8 rounded-md border border-admin-border p-0 shrink-0"
          :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
          :style="{ backgroundColor: bgColor }"
          @click="showColorPicker = !showColorPicker"
        ></button>
        <input
          type="text"
          :value="bgColor"
          :disabled="readOnly"
          class="w-24 px-2 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
          @change="emit('update:bgColor', ($event.target as HTMLInputElement).value)"
        >
        <button
          v-if="originalBgColor && bgColor !== originalBgColor"
          class="bg-reset"
          :title="t('theme.backgroundPanel.resetToSaved')"
          @click="emit('update:bgColor', originalBgColor)"
        >
          <div class="i-carbon-undo text-xs"></div>
        </button>
      </div>
      <div v-if="showColorPicker && !readOnly" class="mt-2">
        <ChromePicker
          :model-value="bgColor"
          @update:model-value="(c: any) => emit('update:bgColor', colorToHex(typeof c === 'string' ? c : c.hex))"
        />
      </div>
    </div>

    <!-- Gradient -->
    <div v-if="activeMode === 'gradient'" class="bg-section">
      <label class="bg-label">{{ t('theme.backgroundPanel.presets') }}</label>
      <div class="grid grid-cols-4 gap-1.5 mb-3">
        <button
          v-for="preset in CSS_BG_PRESETS"
          :key="preset.name"
          :disabled="readOnly"
          class="h-8 rounded border border-admin-border cursor-pointer transition-all hover:border-admin-accent hover:scale-105 p-0"
          :style="{ background: preset.value }"
          :title="preset.name"
          @click="applyPreset(preset.value)"
        ></button>
      </div>

      <label class="bg-label">{{ t('theme.backgroundPanel.customGradient') }}</label>
      <GradientEditor
        v-model:stops="gradientStops"
        v-model:direction="gradientDirection"
        :read-only="readOnly"
        :original-value="originalBgImage"
        @apply="applyGradient"
      />
      <button
        v-if="!readOnly && liveModes.has('gradient')"
        class="bg-btn bg-btn-muted mt-2 text-xs"
        :disabled="!canClear('gradient')"
        @click="clearGradient"
      >{{ t('theme.backgroundPanel.clearGradient') }}</button>
    </div>

    <!-- Image / Wallpaper -->
    <div v-if="activeMode === 'image'" class="bg-section">
      <label class="bg-label">{{ t('theme.backgroundPanel.bgImage') }}</label>
      <div v-if="wallpaperUrl" class="bg-image-preview">
        <img :src="wallpaperUrl" class="bg-image-thumb" :alt="t('theme.backgroundPanel.bgImageAlt')">
      </div>
      <div v-else class="bg-image-empty">
        <div class="i-carbon-image text-lg text-admin-muted"></div>
        <span class="text-xs text-admin-muted">{{ t('theme.backgroundPanel.noImageSelected') }}</span>
      </div>
      <div class="flex gap-2 mt-2 mb-3">
        <button
          v-if="!readOnly"
          class="bg-btn"
          @click="mediaPickTarget = 'wallpaper'"
        >{{ t('theme.backgroundPanel.browse') }}</button>
        <button
          v-if="!readOnly && bgImage !== 'none'"
          class="bg-btn bg-btn-muted"
          :disabled="!canClear('image')"
          @click="clearImage"
        >{{ t('theme.backgroundPanel.clear') }}</button>
      </div>

      <!-- Controls only shown when an image is set -->
      <template v-if="hasImage">
        <!-- Size -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.size') }}</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="s in ['cover', 'contain', 'auto', 'custom']"
            :key="s"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgSize === s || (s === 'custom' && !['cover', 'contain', 'auto'].includes(bgSize)) ? 'bg-seg-active' : ''"
            @click="emit('update:bgProp', 'bg-size', s)"
          >{{ s }}</button>
        </div>

        <!-- Position (9-point grid) -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.position') }}</label>
        <div class="bg-pos-row mb-3">
          <div class="bg-pos-grid">
            <button
              v-for="pos in BG_POSITIONS"
              :key="pos"
              class="bg-pos-dot"
              :class="{ 'bg-pos-active': bgPosition === pos }"
              :disabled="readOnly"
              :title="pos"
              @click="emit('update:bgProp', 'bg-position', pos)"
            ></button>
          </div>
          <span class="text-xs text-admin-muted">{{ bgPosition }}</span>
        </div>

        <!-- Repeat -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.repeat') }}</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="r in [{ v: 'no-repeat', l: t('theme.backgroundPanel.repeatNone') }, { v: 'repeat', l: t('theme.backgroundPanel.repeatAll') }, { v: 'repeat-x', l: 'X' }, { v: 'repeat-y', l: 'Y' }]"
            :key="r.v"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgRepeat === r.v ? 'bg-seg-active' : ''"
            @click="emit('update:bgProp', 'bg-repeat', r.v)"
          >{{ r.l }}</button>
        </div>

        <!-- Attachment -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.attachment') }}</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="a in ['scroll', 'fixed']"
            :key="a"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgAttachment === a ? 'bg-seg-active' : ''"
            @click="emit('update:bgProp', 'bg-attachment', a)"
          >{{ a }}</button>
        </div>

        <!-- Opacity -->
        <RangeSlider
          :model-value="bgOpacityNum"
          :min="0" :max="1" :step="0.05"
          :label="t('theme.backgroundPanel.opacity')" unit=""
          :default-value="1"
          :snaps="[0, 0.25, 0.5, 0.75, 1]"
          :disabled="readOnly"
          class="mb-3"
          @update:model-value="emit('update:bgProp', 'bg-opacity', String($event))"
        />

        <!-- Blend mode -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.blendMode') }}</label>
        <select
          :value="bgBlend"
          :disabled="readOnly"
          class="bg-select mb-3"
          @change="emit('update:bgProp', 'bg-blend', ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="bm in BLEND_MODES" :key="bm.value" :value="bm.value">{{ bm.label }}</option>
        </select>

        <!-- Film filter -->
        <label class="bg-sublabel">{{ t('theme.backgroundPanel.filmFilter') }}</label>
        <select
          :value="activeFilmMode"
          :disabled="readOnly"
          class="bg-select mb-3"
          @change="handleFilmChange(($event.target as HTMLSelectElement).value)"
        >
          <option value="none">{{ t('theme.backgroundPanel.filmNone') }}</option>
          <option value="bw">{{ t('theme.backgroundPanel.filmBw') }}</option>
          <option value="desaturated">{{ t('theme.backgroundPanel.filmDesaturated') }}</option>
          <option value="warm">{{ t('theme.backgroundPanel.filmWarm') }}</option>
          <option value="cool">{{ t('theme.backgroundPanel.filmCool') }}</option>
          <option value="faded">{{ t('theme.backgroundPanel.filmFaded') }}</option>
        </select>

        <!-- Crush blacks -->
        <RangeSlider :model-value="bgCrush" :min="0" :max="80" :step="5"
          :label="t('theme.backgroundPanel.crushBlacks')" :default-value="0" :disabled="readOnly" class="mb-3"
          @update:model-value="handleCrushChange($event)"
        />
      </template>
    </div>

    <!-- Effect -->
    <div v-if="activeMode === 'effect'" class="bg-section">
      <BgEffectControls
        :bg-effect="bgEffect"
        :read-only="readOnly"
        @update:bg-effect="onEffectUpdate"
      />

      <button
        v-if="!readOnly && bgEffect.effect !== 'none'"
        class="bg-btn bg-btn-muted mt-2 text-xs"
        :disabled="!canClear('effect')"
        @click="clearEffect"
      >{{ t('theme.backgroundPanel.clearEffect') }}</button>
    </div>

    <!-- Backdrop: page-top artwork that bleeds into the page. Coexists with
         every background mode (it is a separate layer, not a fifth tab). -->
    <div class="bg-section mt-4" data-testid="backdrop-section">
      <div class="flex items-center justify-between mb-1">
        <span class="text-xs font-semibold text-admin-fg">{{ t('theme.backgroundPanel.backdropTitle') }}</span>
        <ToggleSwitch
          :model-value="backdrop?.visible ?? false"
          :disabled="readOnly"
          data-testid="backdrop-visible"
          @update:model-value="patchBackdrop({ visible: $event })"
        />
      </div>
      <p class="text-[10px] leading-snug text-admin-muted mb-3">{{ t('theme.backgroundPanel.backdropHint') }}</p>

      <template v-if="backdrop?.visible">
        <!-- image slot -->
        <div class="flex items-center gap-2 mb-2">
          <span class="text-[11px] text-admin-muted w-12 shrink-0">{{ t('theme.backgroundPanel.backdropImage') }}</span>
          <span class="backdrop-thumb">
            <img v-if="backdrop?.image" :src="backdropSrc(backdrop.image)" alt="">
            <span v-else class="backdrop-none">{{ t('components.fieldRenderer.noImage') }}</span>
          </span>
          <button type="button" class="bg-btn text-xs" :disabled="readOnly" data-testid="backdrop-pick-image"
            @click="mediaPickTarget = 'backdrop-image'">{{ t('theme.backgroundPanel.browse') }}</button>
          <button v-if="backdrop?.image" type="button" class="bg-btn bg-btn-muted text-xs" :disabled="readOnly"
            data-testid="backdrop-remove-image"
            @click="patchBackdrop({ image: '' })">{{ t('common.remove') }}</button>
        </div>
        <!-- video slot -->
        <div class="flex items-center gap-2 mb-2">
          <span class="text-[11px] text-admin-muted w-12 shrink-0">{{ t('theme.backgroundPanel.backdropVideo') }}</span>
          <span class="text-[11px] truncate max-w-40" :class="backdrop?.video ? 'text-admin-fg' : 'text-admin-muted'">
            {{ backdrop?.video || t('components.fieldRenderer.noImage') }}
          </span>
          <button type="button" class="bg-btn text-xs" :disabled="readOnly" data-testid="backdrop-pick-video"
            @click="mediaPickTarget = 'backdrop-video'">{{ t('theme.backgroundPanel.browse') }}</button>
          <button v-if="backdrop?.video" type="button" class="bg-btn bg-btn-muted text-xs" :disabled="readOnly"
            data-testid="backdrop-remove-video"
            @click="patchBackdrop({ video: '' })">{{ t('common.remove') }}</button>
        </div>
        <p class="text-[10px] text-admin-muted mb-3">{{ t('theme.backgroundPanel.backdropVideoHint') }}</p>

        <div class="flex items-center gap-2 mb-2">
          <span class="text-[11px] text-admin-muted w-12 shrink-0">{{ t('theme.backgroundPanel.backdropMode') }}</span>
          <SegmentedControl
            :model-value="backdrop?.mode ?? 'scroll'"
            :options="[
              { value: 'scroll', label: t('theme.backgroundPanel.backdropModeScroll') },
              { value: 'parallax', label: t('theme.backgroundPanel.backdropModeParallax') },
              { value: 'fixed', label: t('theme.backgroundPanel.backdropModeFixed') },
            ]"
            :disabled="readOnly"
            @update:model-value="patchBackdrop({ mode: $event as BackdropConfig['mode'] })"
          />
        </div>
        <div class="flex items-center gap-2 mb-2">
          <span class="text-[11px] text-admin-muted w-12 shrink-0">{{ t('theme.backgroundPanel.backdropFade') }}</span>
          <SegmentedControl
            :model-value="backdrop?.fade ?? 'medium'"
            :options="[
              { value: 'none', label: t('theme.backgroundPanel.backdropFadeNone') },
              { value: 'short', label: t('theme.backgroundPanel.backdropFadeShort') },
              { value: 'medium', label: t('theme.backgroundPanel.backdropFadeMedium') },
              { value: 'long', label: t('theme.backgroundPanel.backdropFadeLong') },
            ]"
            :disabled="readOnly"
            @update:model-value="patchBackdrop({ fade: $event as BackdropConfig['fade'] })"
          />
        </div>
        <div class="flex items-center gap-2 mb-2">
          <span class="text-[11px] text-admin-muted w-12 shrink-0">{{ t('theme.backgroundPanel.backdropHeight') }}</span>
          <input
            type="text"
            class="backdrop-height-input"
            :class="{ 'backdrop-height-input--invalid': backdropHeightInvalid }"
            :value="backdrop?.height ?? DEFAULT_BACKDROP.height"
            :disabled="readOnly"
            :placeholder="DEFAULT_BACKDROP.height"
            data-testid="backdrop-height"
            @input="onBackdropHeightInput"
            @blur="onBackdropHeightBlur"
            @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
          >
        </div>
        <RangeSlider
          :model-value="backdrop?.opacity ?? 100" :min="10" :max="100" :step="5"
          :label="t('theme.backgroundPanel.backdropOpacity')" :default-value="100" :disabled="readOnly"
          @update:model-value="patchBackdrop({ opacity: $event })"
        />
      </template>
    </div>

    <!-- Media picker modal: serves the backdrop image/video slots and the
         wallpaper slot — one modal, routed by mediaPickTarget. -->
    <MediaPickerModal
      v-if="mediaPickTarget"
      @select="onMediaPicked"
      @close="mediaPickTarget = null"
    />
  </div>
</template>

<style scoped>
.bg-panel {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

/* ── Mode selector ── */
.bg-modes {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 2px;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
}

.bg-toolbar {
  display: flex;
  gap: 4px;
  margin: -6px 0 -4px;
}
.bg-toolbar-btn {
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 2px 7px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  background: var(--admin-surface);
  color: var(--admin-muted);
  font-size: 10px;
  cursor: pointer;
  transition: all 0.15s;
}
.bg-toolbar-btn:hover { border-color: var(--admin-accent); color: var(--admin-accent); }
.bg-toolbar-active { background: var(--admin-accent-soft); border-color: var(--admin-accent); color: var(--admin-accent); }

.bg-mode-btn {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.15rem;
  padding: 0.5rem 0.25rem;
  border: none;
  cursor: pointer;
  font-size: 0.6rem;
  font-weight: 500;
  transition: all 0.15s;
  background: var(--admin-surface);
  color: var(--admin-muted);
}
.bg-mode-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.bg-mode-active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
}

.bg-mode-icon-wrap {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
}

.bg-mode-live {
  position: absolute;
  top: -2px;
  right: -4px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
  border: 1px solid #fff;
}

/* ── Section content ── */
.bg-section {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.bg-label {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--admin-fg);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bg-sublabel {
  font-size: 0.65rem;
  color: var(--admin-muted);
  display: block;
  margin-bottom: 0.2rem;
}

.bg-reset {
  color: var(--admin-border);
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.15rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.bg-reset:hover { color: var(--admin-accent); }

/* ── Shared controls ── */
.bg-select {
  width: 100%;
  padding: 0.35rem 0.5rem;
  font-size: 0.75rem;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.bg-select:focus { border-color: var(--admin-accent); }

.bg-segmented {
  display: flex;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
}

.bg-seg-btn {
  flex: 1;
  padding: 0.35rem 0.25rem;
  font-size: 0.65rem;
  border: none;
  cursor: pointer;
  transition: all 0.15s;
  background: var(--admin-surface);
  color: var(--admin-muted);
  text-transform: capitalize;
}
.bg-seg-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.bg-seg-active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
  font-weight: 500;
}

.bg-btn {
  padding: 0.35rem 0.75rem;
  font-size: 0.7rem;
  border: none;
  border-radius: 4px;
  background: var(--admin-accent);
  color: #fff;
  cursor: pointer;
  transition: filter 0.15s;
}
.bg-btn:hover { filter: brightness(0.9); }
.bg-btn-muted {
  background: var(--admin-bg);
  color: var(--admin-muted);
}
.bg-btn-muted:hover { background: var(--admin-border); }

.bg-image-preview {
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
  max-height: 120px;
}

.bg-image-thumb {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.bg-image-empty {
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  height: 80px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.25rem;
  background: var(--admin-surface);
}

/* ── Position grid (9-point) ── */
.bg-pos-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.bg-pos-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 3px;
  width: 72px;
}

.bg-pos-dot {
  width: 22px;
  height: 22px;
  border-radius: 4px;
  border: 1px solid var(--admin-border);
  background: var(--admin-surface);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.1s;
  padding: 0;
}
.bg-pos-dot:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.bg-pos-active {
  border-color: var(--admin-accent);
  background: var(--admin-accent-soft);
}
.bg-pos-active::after {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--admin-accent);
}

.backdrop-thumb {
  width: 2.2rem; height: 2.2rem; border-radius: 5px; overflow: hidden; flex: none;
  border: 1px dashed var(--admin-border); background: var(--admin-bg);
  display: flex; align-items: center; justify-content: center;
}
.backdrop-thumb img { width: 100%; height: 100%; object-fit: cover; }
.backdrop-thumb:has(img) { border-style: solid; }
.backdrop-none { font-size: 0.55rem; color: var(--admin-muted); }
.backdrop-height-input {
  width: 5rem; padding: 3px 6px; font-size: 12px;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none;
}
.backdrop-height-input:focus { border-color: var(--admin-accent); }
.backdrop-height-input--invalid { border-color: var(--admin-danger); }
</style>
