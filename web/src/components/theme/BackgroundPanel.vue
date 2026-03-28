<script setup lang="ts">
import { ref, computed } from 'vue'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'
import GradientEditor from './GradientEditor.vue'
import type { GradientStop } from './GradientEditor.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'

export type BgMode = 'solid' | 'gradient' | 'image' | 'effect'

export interface BgEffect {
  effect: string
  [key: string]: unknown
}

const EFFECT_DEFAULTS: Record<string, Partial<BgEffect>> = {
  none: {},
  starfield: { stars: 600, drift: 'left', speed: 'normal', shooting: true, parallax: true, invertColors: false },
  topographic: { speed: 3, density: 20, colorScheme: 'white' },
  camouflage: { scheme: 0 },
  lava: { speed: 5, chroma: 0, scheme: 0, customColor1: '#6366f1', customColor2: '#ec4899', customBg: '#0a0a14' },
  prism: { glow: 8, beamInterval: 4, strictValidation: true },
  mondrian: { speed: 5, cardStyle: 'glass' },
  grain: { grain: 40, grainSize: 1, speed: 'normal', colorMode: 'mono', vignette: 0, flicker: 0, brightnessGrain: 'off' },
  pappi: { mode: 'dark' },
  sky: { timeOfDay: 'day', windSpeed: 0.4, clouds: 18, ships: 3, showZeppelins: true, showGalleons: true, castle: true, parallax: true },
}

const CSS_BG_PRESETS = [
  { name: 'Night Sky', value: 'linear-gradient(to bottom, #010308 0%, #020510 20%, #06101e 65%, #0a1e30 92%, #0c2538 100%)' },
  { name: 'Sunset', value: 'linear-gradient(to bottom, #0f0c29, #302b63, #24243e)' },
  { name: 'Ocean', value: 'linear-gradient(135deg, #0c3547, #1a5276, #2980b9)' },
  { name: 'Forest', value: 'linear-gradient(to bottom, #0a1a0f, #1a3a2a, #2d5a3e)' },
  { name: 'Warm', value: 'linear-gradient(135deg, #2c1810, #4a2520, #6b3a30)' },
  { name: 'Dots', value: 'radial-gradient(circle, rgba(255,255,255,0.05) 1px, transparent 1px)' },
  { name: 'Grid', value: 'linear-gradient(rgba(255,255,255,0.03) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.03) 1px, transparent 1px)' },
]

import type { BgSizePreset, BgPosition, BgRepeat, BgAttachment, BlendMode } from '@/types/decoration'
import { BG_POSITIONS, BLEND_MODES } from '@/types/decoration'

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
}>()

const emit = defineEmits<{
  'update:bgColor': [value: string]
  'update:bgImage': [value: string]
  'update:bgEffect': [value: BgEffect]
  'update:bgProp': [name: string, value: string]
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

// --- Media picker ---
const showMediaPicker = ref(false)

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

function onMediaSelect(url: string) {
  clearOthers('image')
  emit('update:bgImage', `url(${url})`)
  showMediaPicker.value = false
}

function selectEffect(effect: string) {
  if (effect !== 'none') clearOthers('effect')
  emit('update:bgEffect', { effect, ...EFFECT_DEFAULTS[effect] || {} })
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

// --- WebGL availability (for lava/prism warnings) ---
const webglAvailable = computed(() => {
  try {
    const c = document.createElement('canvas')
    return !!(c.getContext('webgl') || c.getContext('experimental-webgl'))
  } catch { return false }
})

const WEBGL_EFFECTS = ['lava', 'prism']
const needsWebgl = computed(() => WEBGL_EFFECTS.includes(props.bgEffect.effect))

const MODES: { key: BgMode; label: string; icon: string }[] = [
  { key: 'solid', label: 'Solid', icon: 'i-carbon-color-palette' },
  { key: 'gradient', label: 'Gradient', icon: 'i-carbon-gradient' },
  { key: 'image', label: 'Image', icon: 'i-carbon-image' },
  { key: 'effect', label: 'Effect', icon: 'i-sakka-effects' },
]
</script>

<template>
  <div class="bg-panel">
    <!-- Toolbar -->
    <div class="bg-toolbar">
      <button
        class="bg-toolbar-btn"
        :class="{ 'bg-toolbar-active': layerMode }"
        :title="layerMode ? 'Layer mode: backgrounds stack' : 'Single mode: one at a time'"
        @click="layerMode = !layerMode"
      >
        <div class="i-carbon-layers" style="font-size:11px;"></div>
        <span>{{ layerMode ? 'Layer' : 'Single' }}</span>
      </button>
    </div>

    <!-- Mode selector -->
    <div class="bg-modes">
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
          <span v-if="liveModes.has(m.key)" class="bg-mode-live" title="Active"></span>
        </div>
        <span>{{ m.label }}</span>
      </button>
    </div>

    <!-- Solid color -->
    <div v-if="activeMode === 'solid'" class="bg-section">
      <label class="bg-label">Background Color</label>
      <div class="flex items-center gap-2">
        <button
          class="w-8 h-8 rounded-md border border-gray-300 p-0 shrink-0"
          :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
          :style="{ backgroundColor: bgColor }"
          @click="showColorPicker = !showColorPicker"
        ></button>
        <input
          type="text"
          :value="bgColor"
          :disabled="readOnly"
          class="w-24 px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400 disabled:bg-gray-50 disabled:text-gray-400"
          @change="emit('update:bgColor', ($event.target as HTMLInputElement).value)"
        >
        <button
          v-if="originalBgColor && bgColor !== originalBgColor"
          class="bg-reset"
          title="Reset to saved"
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
      <label class="bg-label">Presets</label>
      <div class="grid grid-cols-4 gap-1.5 mb-3">
        <button
          v-for="preset in CSS_BG_PRESETS"
          :key="preset.name"
          :disabled="readOnly"
          class="h-8 rounded border border-gray-200 cursor-pointer transition-all hover:border-indigo-400 hover:scale-105 p-0"
          :style="{ background: preset.value }"
          :title="preset.name"
          @click="applyPreset(preset.value)"
        ></button>
      </div>

      <label class="bg-label">Custom Gradient</label>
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
      >Clear gradient</button>
    </div>

    <!-- Image / Wallpaper -->
    <div v-if="activeMode === 'image'" class="bg-section">
      <label class="bg-label">Background Image</label>
      <div v-if="wallpaperUrl" class="bg-image-preview">
        <img :src="wallpaperUrl" class="bg-image-thumb" alt="Background">
      </div>
      <div v-else class="bg-image-empty">
        <div class="i-carbon-image text-lg text-gray-300"></div>
        <span class="text-xs text-gray-300">No image selected</span>
      </div>
      <div class="flex gap-2 mt-2 mb-3">
        <button
          v-if="!readOnly"
          class="bg-btn"
          @click="showMediaPicker = true"
        >Browse</button>
        <button
          v-if="!readOnly && bgImage !== 'none'"
          class="bg-btn bg-btn-muted"
          :disabled="!canClear('image')"
          @click="clearImage"
        >Clear</button>
      </div>

      <!-- Controls only shown when an image is set -->
      <template v-if="hasImage">
        <!-- Size -->
        <label class="bg-sublabel">Size</label>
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
        <label class="bg-sublabel">Position</label>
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
          <span class="text-xs text-gray-400">{{ bgPosition }}</span>
        </div>

        <!-- Repeat -->
        <label class="bg-sublabel">Repeat</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="r in [{ v: 'no-repeat', l: 'None' }, { v: 'repeat', l: 'Repeat' }, { v: 'repeat-x', l: 'X' }, { v: 'repeat-y', l: 'Y' }]"
            :key="r.v"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgRepeat === r.v ? 'bg-seg-active' : ''"
            @click="emit('update:bgProp', 'bg-repeat', r.v)"
          >{{ r.l }}</button>
        </div>

        <!-- Attachment -->
        <label class="bg-sublabel">Attachment</label>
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
          label="Opacity" unit=""
          :default-value="1"
          :snaps="[0, 0.25, 0.5, 0.75, 1]"
          :disabled="readOnly"
          class="mb-3"
          @update:model-value="emit('update:bgProp', 'bg-opacity', String($event))"
        />

        <!-- Blend mode -->
        <label class="bg-sublabel">Blend Mode</label>
        <select
          :value="bgBlend"
          :disabled="readOnly"
          class="bg-select mb-3"
          @change="emit('update:bgProp', 'bg-blend', ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="bm in BLEND_MODES" :key="bm.value" :value="bm.value">{{ bm.label }}</option>
        </select>

        <!-- Film filter -->
        <label class="bg-sublabel">Film Filter</label>
        <select
          :value="activeFilmMode"
          :disabled="readOnly"
          class="bg-select mb-3"
          @change="handleFilmChange(($event.target as HTMLSelectElement).value)"
        >
          <option value="none">None</option>
          <option value="bw">Black & White</option>
          <option value="desaturated">Desaturated</option>
          <option value="warm">Warm Tone</option>
          <option value="cool">Cool Tone</option>
          <option value="faded">Faded</option>
        </select>

        <!-- Crush blacks -->
        <RangeSlider :model-value="bgCrush" :min="0" :max="80" :step="5"
          label="Crush Blacks" :default-value="0" :disabled="readOnly" class="mb-3"
          @update:model-value="handleCrushChange($event)"
        />
      </template>
    </div>

    <!-- Effect (starfield) -->
    <div v-if="activeMode === 'effect'" class="bg-section">
      <label class="bg-label">Background Effect</label>
      <select
        :value="bgEffect.effect"
        :disabled="readOnly"
        class="bg-select mb-3"
        @change="selectEffect(($event.target as HTMLSelectElement).value)"
      >
        <option value="none">None</option>
        <option value="starfield">Starfield</option>
        <option value="topographic">Topographic</option>
        <option value="camouflage">Camouflage</option>
        <option value="lava">Lava Lamp</option>
        <option value="prism">Prism</option>
        <option value="mondrian">Mondrian</option>
        <option value="pappi">Pappi</option>
        <option value="sky">Sky</option>
      </select>

      <!-- WebGL warning -->
      <div v-if="needsWebgl && !webglAvailable" class="flex items-center gap-2 px-3 py-2 mb-3 rounded-md bg-amber-50 border border-amber-200 text-xs text-amber-700">
        <div class="i-carbon-warning-alt text-sm shrink-0"></div>
        <span>WebGL unavailable. This effect requires WebGL — try closing other tabs or restarting the browser.</span>
      </div>

      <!-- Starfield options -->
      <template v-if="bgEffect.effect === 'starfield'">
        <label class="bg-sublabel">Drift Direction</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="dir in ['left', 'right', 'up', 'down', 'none']"
            :key="dir"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgEffect.drift === dir ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, drift: dir })"
          >{{ dir }}</button>
        </div>

        <label class="bg-sublabel">Speed</label>
        <div class="bg-segmented mb-3">
          <button
            v-for="sp in ['slow', 'normal', 'fast']"
            :key="sp"
            :disabled="readOnly"
            class="bg-seg-btn"
            :class="bgEffect.speed === sp ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, speed: sp })"
          >{{ sp }}</button>
        </div>

        <RangeSlider
          :model-value="(bgEffect.stars as number) ?? 600"
          :min="100" :max="1500" :step="50"
          label="Star Density"
          :default-value="600"
          :disabled="readOnly"
          class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, stars: $event })"
        />

        <div class="flex flex-col gap-2 mb-3">
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.shooting" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, shooting: ($event.target as HTMLInputElement).checked })"
            > Shooting stars
          </label>
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.parallax" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, parallax: ($event.target as HTMLInputElement).checked })"
            > Mouse parallax
          </label>
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.invertColors" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, invertColors: ($event.target as HTMLInputElement).checked })"
            > Light mode (dark dots)
          </label>
        </div>
      </template>

      <!-- Topographic options -->
      <template v-if="bgEffect.effect === 'topographic'">
        <RangeSlider :model-value="(bgEffect.speed as number) ?? 3" :min="0" :max="10" :step="1"
          label="Speed" :default-value="3" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
        />
        <RangeSlider :model-value="(bgEffect.density as number) ?? 20" :min="8" :max="40" :step="1"
          label="Contour Density" :default-value="20" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, density: $event })"
        />
        <label class="bg-sublabel">Color Scheme</label>
        <div class="bg-segmented mb-3">
          <button v-for="cs in ['white', 'green', 'blue', 'amber']" :key="cs" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.colorScheme ?? 'white') === cs ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, colorScheme: cs })"
          >{{ cs }}</button>
        </div>
      </template>

      <!-- Camouflage options -->
      <template v-if="bgEffect.effect === 'camouflage'">
        <label class="bg-sublabel">Color Scheme <span class="text-gray-300 ml-1">{{ bgEffect.scheme ?? 0 }}</span></label>
        <div class="bg-segmented mb-3">
          <button v-for="s in [0, 1, 2, 3, 4]" :key="s" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.scheme ?? 0) === s ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, scheme: s })"
          >{{ s }}</button>
        </div>
      </template>

      <!-- Lava options -->
      <template v-if="bgEffect.effect === 'lava'">
        <RangeSlider :model-value="(bgEffect.speed as number) ?? 5" :min="1" :max="20" :step="1"
          label="Speed" :default-value="5" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
        />
        <RangeSlider :model-value="(bgEffect.chroma as number) ?? 0" :min="0" :max="15" :step="1"
          label="Chromatic Aberration" :default-value="0" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, chroma: $event })"
        />
        <label class="bg-sublabel">Color Scheme</label>
        <div class="bg-segmented mb-3">
          <button v-for="s in [0, 1, 2, 3]" :key="s" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.scheme ?? 0) === s ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, scheme: s })"
          >{{ s }}</button>
          <button :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.scheme ?? 0) === -1 ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, scheme: -1 })"
          >Custom</button>
        </div>

        <!-- Custom color pickers (when scheme === -1) -->
        <template v-if="(bgEffect.scheme as number) === -1">
          <div class="grid grid-cols-3 gap-2 mb-3">
            <div>
              <label class="bg-sublabel">Blob 1</label>
              <div class="flex items-center gap-1.5">
                <input type="color"
                  :value="(bgEffect.customColor1 as string) ?? '#6366f1'"
                  :disabled="readOnly"
                  class="w-6 h-6 rounded border border-gray-300 p-0 cursor-pointer"
                  @input="emit('update:bgEffect', { ...bgEffect, customColor1: ($event.target as HTMLInputElement).value })"
                >
                <span class="text-[10px] text-gray-400 font-mono">{{ (bgEffect.customColor1 as string) ?? '#6366f1' }}</span>
              </div>
            </div>
            <div>
              <label class="bg-sublabel">Blob 2</label>
              <div class="flex items-center gap-1.5">
                <input type="color"
                  :value="(bgEffect.customColor2 as string) ?? '#ec4899'"
                  :disabled="readOnly"
                  class="w-6 h-6 rounded border border-gray-300 p-0 cursor-pointer"
                  @input="emit('update:bgEffect', { ...bgEffect, customColor2: ($event.target as HTMLInputElement).value })"
                >
                <span class="text-[10px] text-gray-400 font-mono">{{ (bgEffect.customColor2 as string) ?? '#ec4899' }}</span>
              </div>
            </div>
            <div>
              <label class="bg-sublabel">Background</label>
              <div class="flex items-center gap-1.5">
                <input type="color"
                  :value="(bgEffect.customBg as string) ?? '#0a0a14'"
                  :disabled="readOnly"
                  class="w-6 h-6 rounded border border-gray-300 p-0 cursor-pointer"
                  @input="emit('update:bgEffect', { ...bgEffect, customBg: ($event.target as HTMLInputElement).value })"
                >
                <span class="text-[10px] text-gray-400 font-mono">{{ (bgEffect.customBg as string) ?? '#0a0a14' }}</span>
              </div>
            </div>
          </div>
        </template>
      </template>

      <!-- Prism options -->
      <template v-if="bgEffect.effect === 'prism'">
        <RangeSlider :model-value="(bgEffect.glow as number) ?? 8" :min="0" :max="20" :step="1"
          label="Glow Intensity" :default-value="8" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, glow: $event })"
        />
        <RangeSlider :model-value="(bgEffect.beamInterval as number) ?? 4" :min="1" :max="10" :step="0.5"
          label="Beam Interval" unit="s" :default-value="4" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, beamInterval: $event })"
        />
      </template>

      <!-- Mondrian options -->
      <template v-if="bgEffect.effect === 'mondrian'">
        <RangeSlider :model-value="(bgEffect.speed as number) ?? 5" :min="1" :max="10" :step="1"
          label="Speed" :default-value="5" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
        />
        <label class="bg-sublabel">Card Style</label>
        <div class="bg-segmented mb-3">
          <button v-for="cs in ['glass', 'filled']" :key="cs" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.cardStyle ?? 'glass') === cs ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, cardStyle: cs })"
          >{{ cs }}</button>
        </div>
      </template>

      <!-- Pappi options -->
      <template v-if="bgEffect.effect === 'pappi'">
        <label class="bg-sublabel">Mode</label>
        <div class="bg-segmented mb-3">
          <button v-for="m in ['dark', 'light']" :key="m" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.mode ?? 'dark') === m ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, mode: m })"
          >{{ m }}</button>
        </div>
      </template>

      <!-- Sky options -->
      <template v-if="bgEffect.effect === 'sky'">
        <label class="bg-sublabel">Time of Day</label>
        <div class="bg-segmented mb-3">
          <button v-for="tod in ['auto', 'day', 'sunset', 'night']" :key="tod" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.timeOfDay ?? 'day') === tod ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, timeOfDay: tod })"
          >{{ tod }}</button>
        </div>

        <RangeSlider :model-value="(bgEffect.clouds as number) ?? 18" :min="0" :max="40" :step="1"
          label="Clouds" :default-value="18" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, clouds: $event })"
        />

        <RangeSlider :model-value="(bgEffect.windSpeed as number) ?? 0.4" :min="0" :max="2" :step="0.1"
          label="Wind Speed" :default-value="0.4" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, windSpeed: $event })"
        />

        <RangeSlider :model-value="(bgEffect.ships as number) ?? 3" :min="0" :max="8" :step="1"
          label="Ships" :default-value="3" :disabled="readOnly" class="mb-3"
          @update:model-value="emit('update:bgEffect', { ...bgEffect, ships: $event })"
        />

        <div class="flex flex-col gap-2 mb-3">
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.showZeppelins ?? true" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, showZeppelins: ($event.target as HTMLInputElement).checked })"
            > Zeppelins
          </label>
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.showGalleons ?? true" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, showGalleons: ($event.target as HTMLInputElement).checked })"
            > Galleons
          </label>
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.castle ?? true" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, castle: ($event.target as HTMLInputElement).checked })"
            > Castle
          </label>
          <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
            <input type="checkbox" :checked="bgEffect.parallax ?? true" :disabled="readOnly" class="accent-indigo-500"
              @change="emit('update:bgEffect', { ...bgEffect, parallax: ($event.target as HTMLInputElement).checked })"
            > Mouse parallax
          </label>
        </div>
      </template>

      <button
        v-if="!readOnly && bgEffect.effect !== 'none'"
        class="bg-btn bg-btn-muted mt-2 text-xs"
        :disabled="!canClear('effect')"
        @click="clearEffect"
      >Clear effect</button>
    </div>

    <!-- Media picker modal -->
    <MediaPickerModal
      v-if="showMediaPicker"
      @select="onMediaSelect"
      @close="showMediaPicker = false"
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
  border: 1px solid #e5e7eb;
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
  border: 1px solid #e5e7eb;
  border-radius: 4px;
  background: #fafafa;
  color: #9ca3af;
  font-size: 10px;
  cursor: pointer;
  transition: all 0.15s;
}
.bg-toolbar-btn:hover { border-color: #a5b4fc; color: #6366f1; }
.bg-toolbar-active { background: #eef2ff; border-color: #a5b4fc; color: #4f46e5; }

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
  background: #fff;
  color: #9ca3af;
}
.bg-mode-btn:hover { background: #f9fafb; color: #6b7280; }
.bg-mode-active {
  background: #eef2ff;
  color: #6366f1;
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
  color: #374151;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bg-sublabel {
  font-size: 0.65rem;
  color: #9ca3af;
  display: block;
  margin-bottom: 0.2rem;
}

.bg-reset {
  color: #d1d5db;
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.15rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.bg-reset:hover { color: #6366f1; }

/* ── Shared controls ── */
.bg-select {
  width: 100%;
  padding: 0.35rem 0.5rem;
  font-size: 0.75rem;
  border: 1px solid #d1d5db;
  border-radius: 4px;
  outline: none;
  background: #fff;
}
.bg-select:focus { border-color: #a5b4fc; }

.bg-segmented {
  display: flex;
  border: 1px solid #e5e7eb;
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
  background: #fff;
  color: #9ca3af;
  text-transform: capitalize;
}
.bg-seg-btn:hover { background: #f9fafb; color: #6b7280; }
.bg-seg-active {
  background: #eef2ff;
  color: #6366f1;
  font-weight: 500;
}

.bg-btn {
  padding: 0.35rem 0.75rem;
  font-size: 0.7rem;
  border: none;
  border-radius: 4px;
  background: #6366f1;
  color: #fff;
  cursor: pointer;
  transition: background 0.15s;
}
.bg-btn:hover { background: #4f46e5; }
.bg-btn-muted {
  background: #f3f4f6;
  color: #6b7280;
}
.bg-btn-muted:hover { background: #e5e7eb; }

.bg-image-preview {
  border: 1px solid #e5e7eb;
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
  border: 1px solid #e5e7eb;
  border-radius: 6px;
  height: 80px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.25rem;
  background: #fafbfc;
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
  border: 1px solid #e5e7eb;
  background: #fff;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.1s;
  padding: 0;
}
.bg-pos-dot:hover { border-color: #a5b4fc; background: #f5f3ff; }
.bg-pos-active {
  border-color: #6366f1;
  background: #eef2ff;
}
.bg-pos-active::after {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #6366f1;
}
</style>
