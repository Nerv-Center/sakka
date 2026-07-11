<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'
import { useColorPicker } from '@/composables/useColorPicker'
import { PATTERN_CSS, PRESETS, ICON_OPTIONS, LANGUAGES, resolveTranslations } from './spoiler'
import type { PresetKey } from './spoiler'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()

const props = defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

// --- Label preset + i18n ---
const activePreset = computed(() => (props.config.reveal_preset ?? 'spoiler') as PresetKey)
const activeIcon = computed(() => props.config.reveal_icon ?? '⚠️')
const showI18n = ref(false)

const translations = computed(() => resolveTranslations(props.config))

function selectPreset(key: PresetKey) {
  emit('update', 'reveal_preset', key)
  const preset = PRESETS.find(p => p.key === key)
  if (preset && key !== 'custom') {
    emit('update', 'reveal_icon', preset.icon)
    emit('update', 'reveal_translations', JSON.stringify(preset.translations))
  }
}

function selectIcon(icon: string) {
  emit('update', 'reveal_icon', icon)
}

function updateTranslation(lang: string, text: string) {
  const current = { ...translations.value }
  if (text) {
    current[lang] = text
  } else {
    delete current[lang]
  }
  emit('update', 'reveal_translations', JSON.stringify(current))
  if (activePreset.value !== 'custom') {
    emit('update', 'reveal_preset', 'custom')
  }
}

// --- Censored blur toggle ---
const censorBlurBeforeDisable = ref('1.5')
const censorBlurEnabled = computed(() => +(props.config.censor_blur ?? '1.5') !== 0)

function toggleCensorBlur(checked: boolean) {
  if (!checked) {
    const cur = props.config.censor_blur ?? '1.5'
    if (+cur > 0) censorBlurBeforeDisable.value = cur
    emit('update', 'censor_blur', '0')
  } else {
    emit('update', 'censor_blur', censorBlurBeforeDisable.value)
  }
}

// --- Color picker ---
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })
const pickerKey = ref<string | null>(null)

function _openColorPickerAt(key: string, event: MouseEvent) {
  pickerKey.value = key
  const el = event.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  const pickerHeight = 230
  const fitsBelow = rect.bottom + pickerHeight + 8 < window.innerHeight
  pickerPosition.value = {
    top: fitsBelow ? rect.bottom + 4 : rect.top - pickerHeight - 4,
    left: rect.left,
  }
  togglePicker(key)
}

// --- Pattern image upload ---
function onPatternImage(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    emit('update', 'placeholder_image', reader.result as string)
    emit('update', 'placeholder_pattern', 'image')
  }
  reader.readAsDataURL(file)
  ;(e.target as HTMLInputElement).value = ''
}

function clearPatternImage() {
  emit('update', 'placeholder_image', '')
  emit('update', 'placeholder_pattern', 'none')
}
</script>

<template>
  <!-- Blur mode -->
  <template v-if="activeGroup === 'blur'">
    <RangeSlider
      :model-value="+(config.blur_amount ?? '10')"
      :min="1" :max="30"
      :label="t('componentEditors.spoilerConfig.blurAmountLabel')"
      unit="px"
      :default-value="10"
      compact
      @update:model-value="emit('update', 'blur_amount', String($event))"
    />
  </template>

  <!-- Box mode -->
  <template v-if="activeGroup === 'box'">
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">{{ t('componentEditors.spoilerConfig.overlayColorsLabel') }}</label>
      <div
        class="w-6 h-6 rounded border border-admin-border shrink-0"
        :style="{ background: config.placeholder_bg ?? '#111111' }"
        :title="t('componentEditors.spoilerConfig.backgroundTitle')"
      ></div>
      <div
        class="w-6 h-6 rounded border border-admin-border shrink-0"
        :style="{ background: config.placeholder_fg ?? '#ffffff' }"
        :title="t('componentEditors.spoilerConfig.foregroundTitle')"
      ></div>
      <span class="text-[10px] text-admin-muted">{{ t('componentEditors.spoilerConfig.editInColors') }}</span>
    </div>

    <!-- Pattern selector -->
    <div class="py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg mb-1.5 block">{{ t('componentEditors.spoilerConfig.patternLabel') }}</label>
      <div class="flex flex-wrap gap-1.5 items-center">
        <button
          v-for="pat in ['none', 'stripes', 'crosshatch', 'dots']"
          :key="pat"
          class="w-8 h-8 rounded border-2 cursor-pointer shrink-0 overflow-hidden"
          :class="(config.placeholder_pattern ?? 'none') === pat ? 'border-admin-accent' : 'border-admin-border hover:border-admin-muted'"
          :title="pat"
          :style="{
            background: config.placeholder_bg ?? '#111111',
            backgroundImage: PATTERN_CSS[pat],
          }"
          @click="emit('update', 'placeholder_pattern', pat)"
        >
          <span
            v-if="pat === 'none'"
            class="flex items-center justify-center h-full text-[9px] font-medium"
            :style="{ color: config.placeholder_fg ?? '#ffffff' }"
          >—</span>
        </button>

        <!-- Custom image swatch -->
        <label
          class="w-8 h-8 rounded border-2 cursor-pointer shrink-0 overflow-hidden flex items-center justify-center relative"
          :class="(config.placeholder_pattern ?? 'none') === 'image' ? 'border-admin-accent' : 'border-admin-border hover:border-admin-muted'"
          :style="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image
            ? { backgroundImage: `url('${config.placeholder_image}')`, backgroundSize: 'cover', background: '' }
            : { background: config.placeholder_bg ?? '#111111' }"
          :title="t('componentEditors.spoilerConfig.customImageTitle')"
        >
          <div class="i-carbon-image text-[11px]" :style="{ color: config.placeholder_fg ?? '#ffffff' }"></div>
          <input type="file" accept="image/*" class="hidden" @change="onPatternImage">
        </label>

        <button
          v-if="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image"
          class="text-xs text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer ml-1"
          @click="clearPatternImage"
        >{{ t('componentEditors.spoilerConfig.clearButton') }}</button>
      </div>
    </div>
  </template>

  <!-- Label settings -->
  <template v-if="activeGroup === 'text'">
    <!-- Preset chips -->
    <div class="py-2 border-b border-admin-border">
      <label class="text-xs font-medium text-admin-fg mb-1.5 block">{{ t('componentEditors.spoilerConfig.presetLabel') }}</label>
      <div class="flex flex-wrap gap-1.5">
        <button
          v-for="preset in PRESETS"
          :key="preset.key"
          class="text-xs px-2.5 py-1 rounded-full border cursor-pointer transition-colors"
          :class="activePreset === preset.key
            ? 'bg-admin-accent text-admin-accent-fg border-admin-accent'
            : 'bg-admin-surface text-admin-fg border-admin-border hover:border-admin-accent'"
          @click="selectPreset(preset.key)"
        >{{ preset.label }}</button>
      </div>
    </div>

    <!-- Icon picker -->
    <div class="py-2 border-b border-admin-border">
      <label class="text-xs font-medium text-admin-fg mb-1.5 block">{{ t('componentEditors.spoilerConfig.buttonIconLabel') }}</label>
      <div class="flex gap-1.5 items-center">
        <button
          v-for="icon in ICON_OPTIONS"
          :key="icon || '__none__'"
          class="w-8 h-8 rounded border-2 cursor-pointer flex items-center justify-center text-base transition-colors"
          :class="activeIcon === icon
            ? 'border-admin-accent bg-admin-accent-soft'
            : 'border-admin-border hover:border-admin-muted bg-admin-surface'"
          @click="selectIcon(icon)"
        >{{ icon || '—' }}</button>
      </div>
    </div>

    <!-- i18n translations (collapsible) -->
    <div class="py-2">
      <button
        class="flex items-center gap-1.5 text-xs font-medium text-admin-fg cursor-pointer bg-transparent border-none p-0 hover:text-admin-accent"
        @click="showI18n = !showI18n"
      >
        <span class="transition-transform" :class="showI18n ? 'rotate-90' : ''">▸</span>
        {{ t('componentEditors.spoilerConfig.translationsLabel', { count: Object.keys(translations).length }) }}
      </button>
      <div v-if="showI18n" class="mt-2 space-y-1.5">
        <div v-for="lang in LANGUAGES" :key="lang.code" class="flex items-center gap-2">
          <span class="text-xs text-admin-muted w-6 shrink-0 font-mono">{{ lang.code }}</span>
          <input
            type="text"
            :value="translations[lang.code] ?? ''"
            class="flex-1 text-xs px-2 py-1 rounded border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
            :placeholder="lang.label"
            maxlength="200"
            @input="updateTranslation(lang.code, ($event.target as HTMLInputElement).value)"
          />
        </div>
      </div>
    </div>
  </template>

  <!-- Mosaic mode -->
  <template v-if="activeGroup === 'mosaic'">
    <RangeSlider
      :model-value="+(config.mosaic_block_size ?? '10')"
      :min="4" :max="40" :step="2"
      :label="t('componentEditors.spoilerConfig.blockSizeLabel')"
      unit="px"
      :default-value="10"
      compact
      @update:model-value="emit('update', 'mosaic_block_size', String($event))"
    />
    <div class="flex items-center gap-3 py-2">
      <span class="text-xs font-semibold text-admin-fg uppercase tracking-wide">{{ t('componentEditors.spoilerConfig.censorBlurLabel') }}</span>
      <ToggleSwitch
        :model-value="censorBlurEnabled"
        @update:model-value="toggleCensorBlur($event)"
      />
    </div>
    <RangeSlider
      v-if="censorBlurEnabled"
      :model-value="+(config.censor_blur ?? '1.5')"
      :min="0.5" :max="8" :step="0.5"
      :label="t('componentEditors.spoilerConfig.blurStrengthLabel')"
      unit="px"
      :default-value="1.5"
      compact
      @update:model-value="emit('update', 'censor_blur', String($event))"
    />
  </template>

  <!-- Color picker popover -->
  <Teleport to="body">
    <div
      v-if="openPicker && pickerKey"
      data-color-picker
      class="fixed z-[9999]"
      :style="{ top: pickerPosition.top + 'px', left: pickerPosition.left + 'px' }"
      @mousedown.stop
    >
      <ChromePicker
        :model-value="colorToHex(config[pickerKey] ?? '#000000')"
        @update:model-value="handlePickerChange(pickerKey!, $event, (k, v) => emit('update', k, v))"
      />
    </div>
  </Teleport>
</template>
