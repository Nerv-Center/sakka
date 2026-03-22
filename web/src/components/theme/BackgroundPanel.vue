<script setup lang="ts">
import { ref, computed, watch, toRef } from 'vue'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'
import GradientEditor from './GradientEditor.vue'
import type { GradientStop } from './GradientEditor.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'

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
  lava: { speed: 5, chroma: 0, scheme: 0 },
  prism: { glow: 8, beamInterval: 4, strictValidation: true },
  mondrian: { speed: 5, cardStyle: 'glass' },
  grain: { mode: 'still-life', grain: 40 },
  pappi: { mode: 'dark' },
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

const props = defineProps<{
  bgColor: string
  bgImage: string
  bgEffect: BgEffect
  readOnly?: boolean
  originalBgColor?: string
  originalBgImage?: string
}>()

const emit = defineEmits<{
  'update:bgColor': [value: string]
  'update:bgImage': [value: string]
  'update:bgEffect': [value: BgEffect]
}>()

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

// Sync activeMode when props change (e.g. selecting "None" in effect dropdown)
watch([() => props.bgEffect.effect, () => props.bgImage], () => {
  activeMode.value = detectMode()
})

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

// --- Mode switching: clear ALL other modes when entering a new one ---
function setMode(mode: BgMode) {
  if (mode === activeMode.value) return

  // Always clear gradient/image
  if (mode !== 'gradient' && mode !== 'image') {
    emit('update:bgImage', 'none')
  }
  // Always clear effect
  if (mode !== 'effect' && props.bgEffect.effect !== 'none') {
    emit('update:bgEffect', { ...props.bgEffect, effect: 'none' })
  }

  activeMode.value = mode
}

// Which mode is actually "live" (has non-default state applied)?
const liveMode = computed<BgMode | null>(() => {
  if (props.bgEffect.effect !== 'none') return 'effect'
  if (props.bgImage && props.bgImage !== 'none') {
    if (props.bgImage.startsWith('url(')) return 'image'
    return 'gradient'
  }
  return 'solid'
})

function applyGradient() {
  emit('update:bgImage', gradientPreview.value)
}

function applyPreset(value: string) {
  emit('update:bgImage', value)
}

function onMediaSelect(url: string) {
  emit('update:bgImage', `url(${url})`)
  showMediaPicker.value = false
}

function clearImage() {
  emit('update:bgImage', 'none')
}

// Extract wallpaper URL for display
const wallpaperUrl = computed(() => {
  const m = props.bgImage.match(/^url\((.+)\)$/)
  return m ? m[1] : ''
})

const MODES: { key: BgMode; label: string; icon: string }[] = [
  { key: 'solid', label: 'Solid', icon: 'i-carbon-color-palette' },
  { key: 'gradient', label: 'Gradient', icon: 'i-carbon-gradient' },
  { key: 'image', label: 'Image', icon: 'i-carbon-image' },
  { key: 'effect', label: 'Effect', icon: 'i-sakka-effects' },
]
</script>

<template>
  <div class="bg-panel">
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
          <span v-if="liveMode === m.key" class="bg-mode-live" title="Active"></span>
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
    </div>

    <!-- Image / Wallpaper -->
    <div v-if="activeMode === 'image'" class="bg-section">
      <label class="bg-label">Background Image</label>
      <div v-if="wallpaperUrl" class="bg-image-preview">
        <img :src="wallpaperUrl" class="bg-image-thumb" alt="Background">
      </div>
      <div class="flex gap-2 mt-2">
        <button
          v-if="!readOnly"
          class="bg-btn"
          @click="showMediaPicker = true"
        >Browse</button>
        <button
          v-if="!readOnly && bgImage !== 'none'"
          class="bg-btn bg-btn-muted"
          @click="clearImage"
        >Clear</button>
      </div>
    </div>

    <!-- Effect (starfield) -->
    <div v-if="activeMode === 'effect'" class="bg-section">
      <label class="bg-label">Background Effect</label>
      <select
        :value="bgEffect.effect"
        :disabled="readOnly"
        class="bg-select mb-3"
        @change="emit('update:bgEffect', { effect: ($event.target as HTMLSelectElement).value, ...EFFECT_DEFAULTS[($event.target as HTMLSelectElement).value] || {} })"
      >
        <option value="none">None</option>
        <option value="starfield">Starfield</option>
        <option value="topographic">Topographic</option>
        <option value="camouflage">Camouflage</option>
        <option value="lava">Lava Lamp</option>
        <option value="prism">Prism</option>
        <option value="mondrian">Mondrian</option>
        <option value="grain">Film Grain</option>
        <option value="pappi">Pappi</option>
      </select>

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

        <label class="bg-sublabel">
          Star Density
          <span class="text-gray-300 ml-1">{{ bgEffect.stars }}</span>
        </label>
        <input
          type="range"
          :value="bgEffect.stars"
          :disabled="readOnly"
          min="100" max="1500" step="50"
          class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, stars: +($event.target as HTMLInputElement).value })"
        >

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
        <label class="bg-sublabel">Speed <span class="text-gray-300 ml-1">{{ bgEffect.speed ?? 3 }}</span></label>
        <input type="range" :value="bgEffect.speed ?? 3" :disabled="readOnly" min="0" max="10" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, speed: +($event.target as HTMLInputElement).value })"
        >
        <label class="bg-sublabel">Contour Density <span class="text-gray-300 ml-1">{{ bgEffect.density ?? 20 }}</span></label>
        <input type="range" :value="bgEffect.density ?? 20" :disabled="readOnly" min="8" max="40" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, density: +($event.target as HTMLInputElement).value })"
        >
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
        <label class="bg-sublabel">Speed <span class="text-gray-300 ml-1">{{ bgEffect.speed ?? 5 }}</span></label>
        <input type="range" :value="bgEffect.speed ?? 5" :disabled="readOnly" min="1" max="20" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, speed: +($event.target as HTMLInputElement).value })"
        >
        <label class="bg-sublabel">Chromatic Aberration <span class="text-gray-300 ml-1">{{ bgEffect.chroma ?? 0 }}</span></label>
        <input type="range" :value="bgEffect.chroma ?? 0" :disabled="readOnly" min="0" max="15" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, chroma: +($event.target as HTMLInputElement).value })"
        >
        <label class="bg-sublabel">Color Scheme</label>
        <div class="bg-segmented mb-3">
          <button v-for="s in [0, 1, 2, 3]" :key="s" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.scheme ?? 0) === s ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, scheme: s })"
          >{{ s }}</button>
        </div>
      </template>

      <!-- Prism options -->
      <template v-if="bgEffect.effect === 'prism'">
        <label class="bg-sublabel">Glow Intensity <span class="text-gray-300 ml-1">{{ bgEffect.glow ?? 8 }}</span></label>
        <input type="range" :value="bgEffect.glow ?? 8" :disabled="readOnly" min="0" max="20" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, glow: +($event.target as HTMLInputElement).value })"
        >
        <label class="bg-sublabel">Beam Interval (s) <span class="text-gray-300 ml-1">{{ bgEffect.beamInterval ?? 4 }}</span></label>
        <input type="range" :value="bgEffect.beamInterval ?? 4" :disabled="readOnly" min="1" max="10" step="0.5" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, beamInterval: +($event.target as HTMLInputElement).value })"
        >
      </template>

      <!-- Mondrian options -->
      <template v-if="bgEffect.effect === 'mondrian'">
        <label class="bg-sublabel">Speed <span class="text-gray-300 ml-1">{{ bgEffect.speed ?? 5 }}</span></label>
        <input type="range" :value="bgEffect.speed ?? 5" :disabled="readOnly" min="1" max="10" step="1" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, speed: +($event.target as HTMLInputElement).value })"
        >
        <label class="bg-sublabel">Card Style</label>
        <div class="bg-segmented mb-3">
          <button v-for="cs in ['glass', 'filled']" :key="cs" :disabled="readOnly" class="bg-seg-btn"
            :class="(bgEffect.cardStyle ?? 'glass') === cs ? 'bg-seg-active' : ''"
            @click="emit('update:bgEffect', { ...bgEffect, cardStyle: cs })"
          >{{ cs }}</button>
        </div>
      </template>

      <!-- Grain options -->
      <template v-if="bgEffect.effect === 'grain'">
        <label class="bg-sublabel">Mode</label>
        <select :value="bgEffect.mode ?? 'still-life'" :disabled="readOnly" class="bg-select mb-3"
          @change="emit('update:bgEffect', { ...bgEffect, mode: ($event.target as HTMLSelectElement).value })"
        >
          <option v-for="m in ['still-life', 'darkroom', 'spotlight', 'typography', 'topographic', 'moon', 'void', 'corridor', 'water-drops']"
            :key="m" :value="m">{{ m }}</option>
        </select>
        <label class="bg-sublabel">Grain Intensity <span class="text-gray-300 ml-1">{{ bgEffect.grain ?? 40 }}</span></label>
        <input type="range" :value="bgEffect.grain ?? 40" :disabled="readOnly" min="0" max="100" step="5" class="w-full mb-3"
          @input="emit('update:bgEffect', { ...bgEffect, grain: +($event.target as HTMLInputElement).value })"
        >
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
</style>
