<!-- Full-screen preview of a media file, with zoom and pan for images. -->
<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { AdminMediaEntry } from '@/api/types'
import { useModalDialog } from '@/composables/useModalDialog'
import { classifyMedia } from '@/utils/mediaTypes'
import { formatSize, isImage, isVideo } from '@/components/media/media-file'

defineProps<{
  selected: AdminMediaEntry
}>()

const emit = defineEmits<{
  close: []
}>()

const { t } = useI18n()
const dialogRef = ref<HTMLDialogElement | null>(null)

// Open while mounted; Escape closes it. The dialog fills the viewport, so
// there is no backdrop to click; a click beside the file closes it instead.
useModalDialog(dialogRef, () => emit('close'), () => ({ closeOnBackdrop: false }))

const previewZoom = ref(1)
const previewPanX = ref(0)
const previewPanY = ref(0)
const isPanning = ref(false)
const panStart = ref({ x: 0, y: 0 })
const panOrigin = ref({ x: 0, y: 0 })

function isAudio(name: string): boolean {
  return classifyMedia(name) === 'audio'
}

function onPreviewWheel(e: WheelEvent) {
  e.preventDefault()
  const delta = e.deltaY > 0 ? -0.15 : 0.15
  previewZoom.value = Math.min(8, Math.max(0.25, previewZoom.value + delta * previewZoom.value))
}

function onPreviewPointerDown(e: PointerEvent) {
  if (previewZoom.value <= 1) return
  isPanning.value = true
  panStart.value = { x: e.clientX, y: e.clientY }
  panOrigin.value = { x: previewPanX.value, y: previewPanY.value }
  ;(e.target as HTMLElement).setPointerCapture(e.pointerId)
}

function onPreviewPointerMove(e: PointerEvent) {
  if (!isPanning.value) return
  previewPanX.value = panOrigin.value.x + (e.clientX - panStart.value.x)
  previewPanY.value = panOrigin.value.y + (e.clientY - panStart.value.y)
}

function onPreviewPointerUp() {
  isPanning.value = false
}

function resetPreviewZoom() {
  previewZoom.value = 1
  previewPanX.value = 0
  previewPanY.value = 0
}
</script>

<template>
  <!-- At the end of <body>: drag and drop over the preview stays out of the
       media page's upload handlers. -->
  <Teleport to="body">
    <dialog
      ref="dialogRef"
      :aria-label="selected.filename"
      class="m-0 p-0 w-full h-full max-w-none max-h-none border-none rounded-none shadow-none bg-transparent open:flex open:flex-col backdrop:bg-black/85 backdrop:backdrop-blur-sm"
    >
      <!-- Top bar -->
      <div class="flex items-center justify-between px-4 py-2.5 shrink-0">
        <div class="text-white/80 text-sm font-medium truncate mr-4">
          {{ selected.filename }}, {{ formatSize(selected.size) }}
        </div>
        <button
          class="w-8 h-8 rounded-full bg-white/10 text-white border-none text-lg cursor-pointer flex items-center justify-center hover:bg-white/20 shrink-0"
          :aria-label="t('common.close')"
          @click="emit('close')"
        >
          &times;
        </button>
      </div>

      <!-- Viewport -->
      <div
        data-preview-viewport
        class="flex-1 overflow-hidden relative"
        :class="previewZoom > 1 ? 'cursor-grab' : ''"
        :style="isPanning ? 'cursor: grabbing' : ''"
        @wheel.prevent="isImage(selected.filename) ? onPreviewWheel($event) : undefined"
        @pointerdown="isImage(selected.filename) ? onPreviewPointerDown($event) : undefined"
        @pointermove="onPreviewPointerMove"
        @pointerup="onPreviewPointerUp"
        @click.self="emit('close')"
      >
        <!-- Image viewer with zoom/pan -->
        <div
          v-if="isImage(selected.filename)"
          class="w-full h-full flex items-center justify-center"
        >
          <img
            :src="selected.url"
            :alt="selected.filename"
            class="max-w-full max-h-full object-contain select-none"
            :style="{
              transform: `scale(${previewZoom}) translate(${previewPanX / previewZoom}px, ${previewPanY / previewZoom}px)`,
              transformOrigin: 'center center',
              transition: isPanning ? 'none' : 'transform 0.15s ease',
            }"
            draggable="false"
          >
        </div>

        <!-- Video/audio (no zoom) -->
        <div v-else-if="isVideo(selected.filename)" class="w-full h-full flex items-center justify-center">
          <video
            :src="selected.url"
            controls
            autoplay
            class="max-w-[90vw] max-h-full bg-black rounded-lg"
          ></video>
        </div>
        <div v-else-if="isAudio(selected.filename)" class="w-full h-full flex items-center justify-center">
          <audio :src="selected.url" controls autoplay class="w-[400px] max-w-[90vw]"></audio>
        </div>
      </div>

      <!-- Bottom controls (image only) -->
      <div
        v-if="isImage(selected.filename)"
        class="flex items-center justify-center gap-3 px-4 py-2.5 shrink-0"
      >
        <button
          class="w-7 h-7 rounded bg-white/10 text-white border-none text-sm cursor-pointer flex items-center justify-center hover:bg-white/20"
          title="Zoom out"
          @click="previewZoom = Math.max(0.25, previewZoom - 0.25)"
        >
          &minus;
        </button>
        <input
          type="range"
          min="0.25"
          max="8"
          step="0.05"
          :value="previewZoom"
          class="preview-zoom-slider w-36"
          @input="previewZoom = parseFloat(($event.target as HTMLInputElement).value)"
        >
        <button
          class="w-7 h-7 rounded bg-white/10 text-white border-none text-sm cursor-pointer flex items-center justify-center hover:bg-white/20"
          title="Zoom in"
          @click="previewZoom = Math.min(8, previewZoom + 0.25)"
        >
          +
        </button>
        <span class="text-white/60 text-xs w-12 text-center tabular-nums">{{ Math.round(previewZoom * 100) }}%</span>
        <button
          class="px-2 py-1 rounded bg-white/10 text-white/70 border-none text-[11px] cursor-pointer hover:bg-white/20 hover:text-white"
          title="Reset zoom"
          @click="resetPreviewZoom"
        >
          Fit
        </button>
      </div>
    </dialog>
  </Teleport>
</template>

<style scoped>
/* Zoom slider — thin white track */
.preview-zoom-slider {
  -webkit-appearance: none;
  appearance: none;
  height: 3px;
  background: rgba(255, 255, 255, 0.2);
  border-radius: 2px;
  outline: none;
}
.preview-zoom-slider::-webkit-slider-thumb {
  -webkit-appearance: none;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--admin-surface);
  cursor: pointer;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3);
}
.preview-zoom-slider::-moz-range-thumb {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--admin-surface);
  cursor: pointer;
  border: none;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3);
}
</style>
