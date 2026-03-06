<script setup lang="ts">
import { ref, computed } from 'vue'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '../../utils/css-vars'
import { useColorPicker } from '../../composables/useColorPicker'
import { PATTERN_CSS } from './spoiler'

const props = defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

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

function openColorPickerAt(key: string, event: MouseEvent) {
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
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Blur amount</label>
      <input
        type="range"
        min="1" max="30"
        :value="config.blur_amount ?? '10'"
        class="flex-1 accent-indigo-500"
        @input="emit('update', 'blur_amount', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
        {{ config.blur_amount ?? '10' }}px
      </span>
    </div>
  </template>

  <!-- Box mode -->
  <template v-if="activeGroup === 'box'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Overlay background</label>
      <button
        class="w-6 h-6 rounded border border-gray-300 shrink-0 cursor-pointer"
        :style="{ background: config.placeholder_bg ?? '#111111' }"
        @click="openColorPickerAt('placeholder_bg', $event)"
      ></button>
      <span class="text-xs text-gray-500 font-mono">{{ config.placeholder_bg ?? '#111111' }}</span>
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Overlay text color</label>
      <button
        class="w-6 h-6 rounded border border-gray-300 shrink-0 cursor-pointer"
        :style="{ background: config.placeholder_fg ?? '#ffffff' }"
        @click="openColorPickerAt('placeholder_fg', $event)"
      ></button>
      <span class="text-xs text-gray-500 font-mono">{{ config.placeholder_fg ?? '#ffffff' }}</span>
    </div>

    <!-- Pattern selector -->
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Pattern</label>
      <div class="flex gap-1.5 items-center">
        <button
          v-for="pat in ['none', 'stripes', 'crosshatch', 'dots']"
          :key="pat"
          class="w-8 h-8 rounded border-2 cursor-pointer shrink-0 overflow-hidden"
          :class="(config.placeholder_pattern ?? 'none') === pat ? 'border-indigo-500' : 'border-gray-300 hover:border-gray-400'"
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
          :class="(config.placeholder_pattern ?? 'none') === 'image' ? 'border-indigo-500' : 'border-gray-300 hover:border-gray-400'"
          :style="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image
            ? { backgroundImage: `url('${config.placeholder_image}')`, backgroundSize: 'cover', background: '' }
            : { background: config.placeholder_bg ?? '#111111' }"
          title="Custom image"
        >
          <div class="i-carbon-image text-[11px]" :style="{ color: config.placeholder_fg ?? '#ffffff' }"></div>
          <input type="file" accept="image/*" class="hidden" @change="onPatternImage">
        </label>

        <button
          v-if="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image"
          class="text-xs text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer ml-1"
          @click="clearPatternImage"
        >Clear</button>
      </div>
    </div>
  </template>

  <!-- Text settings -->
  <template v-if="activeGroup === 'text'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Reveal label</label>
      <input
        type="text"
        :value="config.reveal_label ?? '⚠ Spoiler — click to reveal'"
        class="flex-1 text-xs px-2 py-1 rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
        placeholder="⚠ Spoiler — click to reveal"
        maxlength="200"
        @input="emit('update', 'reveal_label', ($event.target as HTMLInputElement).value)"
      />
    </div>
  </template>

  <!-- Mosaic mode -->
  <template v-if="activeGroup === 'mosaic'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Block size</label>
      <input
        type="range"
        min="4" max="40" step="2"
        :value="config.mosaic_block_size ?? '10'"
        class="flex-1 accent-indigo-500"
        @input="emit('update', 'mosaic_block_size', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
        {{ config.mosaic_block_size ?? '10' }}px
      </span>
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Censored blur</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer"
        :checked="censorBlurEnabled"
        @change="toggleCensorBlur(($event.target as HTMLInputElement).checked)"
      />
      <template v-if="censorBlurEnabled">
        <input
          type="range"
          min="0.5" max="8" step="0.5"
          :value="config.censor_blur ?? '1.5'"
          class="flex-1 accent-indigo-500"
          @input="emit('update', 'censor_blur', ($event.target as HTMLInputElement).value)"
        />
        <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
          {{ config.censor_blur ?? '1.5' }}px
        </span>
      </template>
      <span v-else class="text-xs text-gray-400">disabled</span>
    </div>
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
