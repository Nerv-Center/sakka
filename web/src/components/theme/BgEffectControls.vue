<script lang="ts">
// Shared types / constants for the background-effect editor. These live in a
// plain <script> block (not <script setup>) because <script setup> may not
// contain runtime ES exports.

export interface BgEffect {
  effect: string
  [key: string]: unknown
}

/** Per-effect clean defaults. Selecting an effect resets to these so options
 * from a previously-selected effect never leak across. */
export const EFFECT_DEFAULTS: Record<string, Partial<BgEffect>> = {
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

/** The union of every effect's editable field keys, plus the `effect`
 * discriminator. Derived from `EFFECT_DEFAULTS` so it is the single source of
 * truth for classifying a stored background blob's top-level keys: a key belongs
 * to the editable effect iff it appears here; anything else is a reader-only
 * extra the editor doesn't model. Because it is derived from the same map the
 * controls render, the classification set can never drift from what the UI can
 * actually edit. Use `.has(k)` (not `k in obj`, which walks the prototype chain
 * and would misfile inherited names like `toString`/`constructor`). */
export const BG_EFFECT_FIELDS: ReadonlySet<string> = new Set<string>([
  'effect',
  ...Object.values(EFFECT_DEFAULTS).flatMap(fields => Object.keys(fields)),
])
</script>

<script setup lang="ts">
// Background-effect editor: the effect dropdown plus every effect's parameter
// controls. Decoupled from any CSS-var / file-theme coupling so it can be reused
// both inside BackgroundPanel (file themes) and standalone in the token-theme
// workspace (manifest themes). Props in, `update:bgEffect` out — no API calls,
// no layer logic. The owner decides what to do with the emitted value.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import RangeSlider from '@/components/ui/RangeSlider.vue'

const { t } = useI18n()

const props = defineProps<{
  bgEffect: BgEffect
  readOnly?: boolean
}>()

const emit = defineEmits<{
  'update:bgEffect': [value: BgEffect]
}>()

/** Reset to clean defaults for the chosen effect. */
function selectEffect(effect: string) {
  emit('update:bgEffect', { effect, ...EFFECT_DEFAULTS[effect] || {} })
}

// --- WebGL availability (for lava/prism warnings) ---
const webglAvailable = computed(() => {
  try {
    const c = document.createElement('canvas')
    return !!(c.getContext('webgl') || c.getContext('experimental-webgl'))
  } catch { return false }
})

const WEBGL_EFFECTS = ['lava', 'prism']
const needsWebgl = computed(() => WEBGL_EFFECTS.includes(props.bgEffect.effect))
</script>

<template>
  <div class="bgfx">
    <label class="bgfx-label">{{ t('theme.bgEffectControls.bgEffect') }}</label>
    <select
      :value="bgEffect.effect"
      :disabled="readOnly"
      class="bgfx-select mb-3"
      @change="selectEffect(($event.target as HTMLSelectElement).value)"
    >
      <option value="none">{{ t('theme.bgEffectControls.effectNone') }}</option>
      <option value="starfield">{{ t('theme.bgEffectControls.effectStarfield') }}</option>
      <option value="topographic">{{ t('theme.bgEffectControls.effectTopographic') }}</option>
      <option value="camouflage">{{ t('theme.bgEffectControls.effectCamouflage') }}</option>
      <option value="lava">{{ t('theme.bgEffectControls.effectLava') }}</option>
      <option value="prism">{{ t('theme.bgEffectControls.effectPrism') }}</option>
      <option value="mondrian">{{ t('theme.bgEffectControls.effectMondrian') }}</option>
      <option value="pappi">{{ t('theme.bgEffectControls.effectPappi') }}</option>
      <option value="sky">{{ t('theme.bgEffectControls.effectSky') }}</option>
    </select>

    <!-- WebGL warning -->
    <div v-if="needsWebgl && !webglAvailable" class="flex items-center gap-2 px-3 py-2 mb-3 rounded-md bg-admin-warning-soft border border-admin-warning-border text-xs text-admin-warning-text">
      <div class="i-carbon-warning-alt text-sm shrink-0"></div>
      <span>{{ t('theme.bgEffectControls.webglWarning') }}</span>
    </div>

    <!-- Starfield options -->
    <template v-if="bgEffect.effect === 'starfield'">
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.driftDirection') }}</label>
      <div class="bgfx-segmented mb-3">
        <button
          v-for="dir in ['left', 'right', 'up', 'down', 'none']"
          :key="dir"
          :disabled="readOnly"
          class="bgfx-seg-btn"
          :class="bgEffect.drift === dir ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, drift: dir })"
        >{{ dir }}</button>
      </div>

      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.speed') }}</label>
      <div class="bgfx-segmented mb-3">
        <button
          v-for="sp in ['slow', 'normal', 'fast']"
          :key="sp"
          :disabled="readOnly"
          class="bgfx-seg-btn"
          :class="bgEffect.speed === sp ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, speed: sp })"
        >{{ sp }}</button>
      </div>

      <RangeSlider
        :model-value="(bgEffect.stars as number) ?? 600"
        :min="100" :max="1500" :step="50"
        :label="t('theme.bgEffectControls.starDensity')"
        :default-value="600"
        :disabled="readOnly"
        class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, stars: $event })"
      />

      <div class="flex flex-col gap-2 mb-3">
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="(bgEffect.shooting as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, shooting: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.shootingStars') }}
        </label>
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="(bgEffect.parallax as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, parallax: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.mouseParallax') }}
        </label>
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="(bgEffect.invertColors as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, invertColors: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.lightMode') }}
        </label>
      </div>
    </template>

    <!-- Topographic options -->
    <template v-if="bgEffect.effect === 'topographic'">
      <RangeSlider :model-value="(bgEffect.speed as number) ?? 3" :min="0" :max="10" :step="1"
        :label="t('theme.bgEffectControls.speed')" :default-value="3" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
      />
      <RangeSlider :model-value="(bgEffect.density as number) ?? 20" :min="8" :max="40" :step="1"
        :label="t('theme.bgEffectControls.contourDensity')" :default-value="20" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, density: $event })"
      />
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.colorScheme') }}</label>
      <div class="bgfx-segmented mb-3">
        <button v-for="cs in ['white', 'green', 'blue', 'amber']" :key="cs" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.colorScheme ?? 'white') === cs ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, colorScheme: cs })"
        >{{ cs }}</button>
      </div>
    </template>

    <!-- Camouflage options -->
    <template v-if="bgEffect.effect === 'camouflage'">
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.colorScheme') }} <span class="text-admin-muted ml-1">{{ bgEffect.scheme ?? 0 }}</span></label>
      <div class="bgfx-segmented mb-3">
        <button v-for="s in [0, 1, 2, 3, 4]" :key="s" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.scheme ?? 0) === s ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, scheme: s })"
        >{{ s }}</button>
      </div>
    </template>

    <!-- Lava options -->
    <template v-if="bgEffect.effect === 'lava'">
      <RangeSlider :model-value="(bgEffect.speed as number) ?? 5" :min="1" :max="20" :step="1"
        :label="t('theme.bgEffectControls.speed')" :default-value="5" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
      />
      <RangeSlider :model-value="(bgEffect.chroma as number) ?? 0" :min="0" :max="15" :step="1"
        :label="t('theme.bgEffectControls.chromaticAberration')" :default-value="0" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, chroma: $event })"
      />
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.colorScheme') }}</label>
      <div class="bgfx-segmented mb-3">
        <button v-for="s in [0, 1, 2, 3]" :key="s" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.scheme ?? 0) === s ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, scheme: s })"
        >{{ s }}</button>
        <button :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.scheme ?? 0) === -1 ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, scheme: -1 })"
        >{{ t('theme.bgEffectControls.custom') }}</button>
      </div>

      <!-- Custom color pickers (when scheme === -1) -->
      <template v-if="(bgEffect.scheme as number) === -1">
        <div class="grid grid-cols-3 gap-2 mb-3">
          <div>
            <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.blob1') }}</label>
            <div class="flex items-center gap-1.5">
              <input type="color"
                :value="(bgEffect.customColor1 as string) ?? '#6366f1'"
                :disabled="readOnly"
                class="w-6 h-6 rounded border border-admin-border p-0 cursor-pointer"
                @input="emit('update:bgEffect', { ...bgEffect, customColor1: ($event.target as HTMLInputElement).value })"
              >
              <span class="text-[10px] text-admin-muted font-mono">{{ (bgEffect.customColor1 as string) ?? '#6366f1' }}</span>
            </div>
          </div>
          <div>
            <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.blob2') }}</label>
            <div class="flex items-center gap-1.5">
              <input type="color"
                :value="(bgEffect.customColor2 as string) ?? '#ec4899'"
                :disabled="readOnly"
                class="w-6 h-6 rounded border border-admin-border p-0 cursor-pointer"
                @input="emit('update:bgEffect', { ...bgEffect, customColor2: ($event.target as HTMLInputElement).value })"
              >
              <span class="text-[10px] text-admin-muted font-mono">{{ (bgEffect.customColor2 as string) ?? '#ec4899' }}</span>
            </div>
          </div>
          <div>
            <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.blobBg') }}</label>
            <div class="flex items-center gap-1.5">
              <input type="color"
                :value="(bgEffect.customBg as string) ?? '#0a0a14'"
                :disabled="readOnly"
                class="w-6 h-6 rounded border border-admin-border p-0 cursor-pointer"
                @input="emit('update:bgEffect', { ...bgEffect, customBg: ($event.target as HTMLInputElement).value })"
              >
              <span class="text-[10px] text-admin-muted font-mono">{{ (bgEffect.customBg as string) ?? '#0a0a14' }}</span>
            </div>
          </div>
        </div>
      </template>
    </template>

    <!-- Prism options -->
    <template v-if="bgEffect.effect === 'prism'">
      <RangeSlider :model-value="(bgEffect.glow as number) ?? 8" :min="0" :max="20" :step="1"
        :label="t('theme.bgEffectControls.glowIntensity')" :default-value="8" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, glow: $event })"
      />
      <RangeSlider :model-value="(bgEffect.beamInterval as number) ?? 4" :min="1" :max="10" :step="0.5"
        :label="t('theme.bgEffectControls.beamInterval')" unit="s" :default-value="4" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, beamInterval: $event })"
      />
    </template>

    <!-- Mondrian options -->
    <template v-if="bgEffect.effect === 'mondrian'">
      <RangeSlider :model-value="(bgEffect.speed as number) ?? 5" :min="1" :max="10" :step="1"
        :label="t('theme.bgEffectControls.speed')" :default-value="5" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, speed: $event })"
      />
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.cardStyle') }}</label>
      <div class="bgfx-segmented mb-3">
        <button v-for="cs in ['glass', 'filled']" :key="cs" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.cardStyle ?? 'glass') === cs ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, cardStyle: cs })"
        >{{ cs }}</button>
      </div>
    </template>

    <!-- Pappi options -->
    <template v-if="bgEffect.effect === 'pappi'">
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.mode') }}</label>
      <div class="bgfx-segmented mb-3">
        <button v-for="m in ['dark', 'light']" :key="m" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.mode ?? 'dark') === m ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, mode: m })"
        >{{ m }}</button>
      </div>
    </template>

    <!-- Sky options -->
    <template v-if="bgEffect.effect === 'sky'">
      <label class="bgfx-sublabel">{{ t('theme.bgEffectControls.timeOfDay') }}</label>
      <div class="bgfx-segmented mb-3">
        <button v-for="tod in ['auto', 'day', 'sunset', 'night']" :key="tod" :disabled="readOnly" class="bgfx-seg-btn"
          :class="(bgEffect.timeOfDay ?? 'day') === tod ? 'bgfx-seg-active' : ''"
          @click="emit('update:bgEffect', { ...bgEffect, timeOfDay: tod })"
        >{{ tod }}</button>
      </div>

      <RangeSlider :model-value="(bgEffect.clouds as number) ?? 18" :min="0" :max="40" :step="1"
        :label="t('theme.bgEffectControls.clouds')" :default-value="18" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, clouds: $event })"
      />

      <RangeSlider :model-value="(bgEffect.windSpeed as number) ?? 0.4" :min="0" :max="2" :step="0.1"
        :label="t('theme.bgEffectControls.windSpeed')" :default-value="0.4" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, windSpeed: $event })"
      />

      <RangeSlider :model-value="(bgEffect.ships as number) ?? 3" :min="0" :max="8" :step="1"
        :label="t('theme.bgEffectControls.ships')" :default-value="3" :disabled="readOnly" class="mb-3"
        @update:model-value="emit('update:bgEffect', { ...bgEffect, ships: $event })"
      />

      <div class="flex flex-col gap-2 mb-3">
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="((bgEffect.showZeppelins ?? true) as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, showZeppelins: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.zeppelins') }}
        </label>
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="((bgEffect.showGalleons ?? true) as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, showGalleons: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.galleons') }}
        </label>
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="((bgEffect.castle ?? true) as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, castle: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.castle') }}
        </label>
        <label class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
          <input type="checkbox" :checked="((bgEffect.parallax ?? true) as boolean)" :disabled="readOnly" class="accent-admin-accent"
            @change="emit('update:bgEffect', { ...bgEffect, parallax: ($event.target as HTMLInputElement).checked })"
          > {{ t('theme.bgEffectControls.mouseParallax') }}
        </label>
      </div>
    </template>
  </div>
</template>

<style scoped>
.bgfx {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.bgfx-label {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--admin-fg);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bgfx-sublabel {
  font-size: 0.65rem;
  color: var(--admin-muted);
  display: block;
  margin-bottom: 0.2rem;
}

.bgfx-select {
  width: 100%;
  padding: 0.35rem 0.5rem;
  font-size: 0.75rem;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.bgfx-select:focus { border-color: var(--admin-accent); }

.bgfx-segmented {
  display: flex;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
}

.bgfx-seg-btn {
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
.bgfx-seg-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.bgfx-seg-active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent-text);
  font-weight: 500;
}
</style>
