<!-- An image with its focal point: the saved point as a solid ring, a suggested point as a dashed ring, and a picking
     mode in which the whole image shows uncropped and a click places the point. Points are 0 to 10000 along each axis. -->
<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import type { FocalPoint } from '@/api/media-metadata'
import { useMediaFileDetailsI18n } from '@/composables/useMediaFileDetailsI18n'

const FOCAL_MAX = 10_000

const props = withDefaults(defineProps<{
  src: string
  modelValue: FocalPoint | null
  disabled?: boolean
  suggested?: FocalPoint | null
  /** Outside picking mode, fill a square and crop the image around the point instead of showing it whole. */
  cover?: boolean
  alt?: string
}>(), { disabled: false, suggested: null, cover: false, alt: '' })

const emit = defineEmits<{ 'update:modelValue': [value: FocalPoint | null] }>()

defineSlots<{
  /** Drawn over the image outside picking mode, for example a button that opens a larger preview. */
  overlay?: () => unknown
}>()

const { t } = useMediaFileDetailsI18n()

const picking = ref(false)
/** The point placed in picking mode; it reaches the parent only on Done. */
const placed = ref<FocalPoint | null>(null)
const shown = computed(() => picking.value ? placed.value : props.modelValue)

const percent = (value: number) => `${value / 100}%`
const valueText = computed(() => shown.value
  ? t('focalPoint.value', { x: Math.round(shown.value.x / 100), y: Math.round(shown.value.y / 100) })
  : t('focalPoint.notSet'))
const objectPosition = computed(() => props.modelValue ? `${percent(props.modelValue.x)} ${percent(props.modelValue.y)}` : '50% 50%')
const boxLabel = computed(() => shown.value
  ? t('focalPoint.pickerLabel', { x: Math.round(shown.value.x / 100), y: Math.round(shown.value.y / 100) })
  : t('focalPoint.pickerLabelNotSet'))

const box = ref<HTMLElement | null>(null)
const startButton = ref<HTMLButtonElement | null>(null)

/** One arrow key press moves the point by 1%, with Shift by 10%. */
const STEP = 100
const BIG_STEP = 1000
const ARROWS: Record<string, readonly [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }
const clamp = (value: number) => Math.min(FOCAL_MAX, Math.max(0, value))

/** The keys are handled on the box, so Escape does not also close a dialog or page around the picker. */
function handleBoxKeydown(event: KeyboardEvent) {
  if (!picking.value || event.ctrlKey || event.altKey || event.metaKey) return
  const arrow = ARROWS[event.key]
  if (arrow) {
    const from = placed.value ?? { x: FOCAL_MAX / 2, y: FOCAL_MAX / 2 }
    const step = event.shiftKey ? BIG_STEP : STEP
    placed.value = { x: clamp(from.x + arrow[0] * step), y: clamp(from.y + arrow[1] * step) }
  } else if (event.key === 'Enter') {
    done()
    focusStartButton()
  } else if (event.key === 'Escape') {
    leave()
    focusStartButton()
  } else {
    return
  }
  event.preventDefault()
  event.stopPropagation()
}

function focusStartButton() { void nextTick(() => startButton.value?.focus()) }

function start() {
  placed.value = props.modelValue
  picking.value = true
  void nextTick(() => box.value?.focus())
}

function leave() {
  picking.value = false
}

// Another image leaves picking mode: a point placed on the old one does not carry over.
watch(() => props.src, leave)

function handleImageClick(event: MouseEvent) {
  if (!picking.value) return
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  if (rect.width <= 0 || rect.height <= 0) return
  const along = (offset: number, size: number) => Math.min(FOCAL_MAX, Math.max(0, Math.round((offset / size) * FOCAL_MAX)))
  placed.value = { x: along(event.clientX - rect.left, rect.width), y: along(event.clientY - rect.top, rect.height) }
}

function done() {
  const point = placed.value
  const current = props.modelValue
  leave()
  if (point && (point.x !== current?.x || point.y !== current?.y)) emit('update:modelValue', point)
}

function clear() {
  leave()
  emit('update:modelValue', null)
}
</script>

<template>
  <div class="focal-picker">
    <div
      class="relative overflow-hidden flex items-center justify-center"
      :class="[cover && 'fp-frame-cover', cover && picking && 'bg-admin-bg', picking && 'fp-picking']"
    >
      <div
        v-if="picking || !cover"
        ref="box"
        data-testid="focal-picker-image"
        class="fp-box relative inline-block max-w-full select-none"
        :tabindex="picking ? 0 : undefined"
        :role="picking ? 'group' : undefined"
        :aria-label="picking ? boxLabel : undefined"
        @click="handleImageClick"
        @keydown="handleBoxKeydown"
      >
        <img :src="src" :alt="alt" class="block max-w-full" :class="!cover && 'max-h-[70vh] rounded-lg'" draggable="false">
        <span v-if="shown" data-testid="focal-picker-point" class="fp-ring border-white" :style="{ left: percent(shown.x), top: percent(shown.y) }" />
        <!-- In cover mode the image is cropped around its point, so a position on the whole image would be drawn in the wrong place. -->
        <span v-if="suggested && !picking && !cover" data-testid="focal-picker-suggested" class="fp-ring border-white border-dashed" :style="{ left: percent(suggested.x), top: percent(suggested.y) }" />
      </div>
      <template v-else>
        <img :src="src" :alt="alt" class="w-full h-full object-cover" :style="{ objectPosition }" draggable="false">
        <span v-if="shown" data-testid="focal-picker-point" class="fp-ring border-white" :style="{ left: percent(shown.x), top: percent(shown.y) }" />
      </template>
      <slot v-if="!picking" name="overlay" />
    </div>

    <div class="fp-row flex items-center gap-1.5 text-[11px] text-admin-muted">
      <span class="i-carbon-center-circle text-xs shrink-0" aria-hidden="true" />
      <span>{{ t('focalPoint.label') }}</span>
      <span class="font-medium text-admin-fg">{{ valueText }}</span>
      <span class="flex-1" />
      <template v-if="!disabled">
        <template v-if="picking">
          <button v-if="modelValue" type="button" class="fp-btn ring-1 ring-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft" @click="clear">{{ t('focalPoint.clear') }}</button>
          <button type="button" class="fp-btn bg-admin-accent text-admin-accent-fg hover:opacity-90" @click="done">{{ t('focalPoint.done') }}</button>
        </template>
        <button v-else ref="startButton" type="button" class="fp-btn ring-1 ring-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft" @click="start">
          {{ modelValue ? t('focalPoint.change') : t('focalPoint.set') }}
        </button>
      </template>
    </div>
  </div>
</template>

<style scoped>
/* A square that sizes its contents: in picking mode the whole image fits inside it. */
.fp-frame-cover { aspect-ratio: 1; container-type: size; }
.fp-frame-cover .fp-box img { max-width: 100cqw; max-height: 100cqh; }

.fp-picking { cursor: crosshair; outline: 2px solid var(--admin-accent); outline-offset: -2px; }

/* The ring is drawn over the photo, so it stays white with a dark edge on any image. */
.fp-ring {
  position: absolute; width: 22px; height: 22px; margin: -11px 0 0 -11px; border-radius: 9999px;
  border-width: 2px; pointer-events: none;
  box-shadow: 0 0 0 1px rgb(0 0 0 / .5), inset 0 0 0 1px rgb(0 0 0 / .5);
}
.fp-ring:not(.border-dashed) { border-style: solid; }

.fp-row { padding: 8px 14px 0; }

.fp-btn {
  padding: 2px 8px; font-size: 11px; font-weight: 500; border-radius: 4px; border: 0; cursor: pointer;
  transition: background-color .15s, opacity .15s;
}
</style>
