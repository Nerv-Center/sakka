<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{ enabled?: boolean }>()
const emit = defineEmits<{ resize: [] }>()
const overview = ref(false)
const { t } = useI18n()
const host = ref<HTMLElement | null>(null)
const availableWidth = ref(0)
const availableHeight = ref(0)
// Zero follows the editor. A chosen width stays fixed across shell resizing.
const targetWidth = ref(0)
// Keep uncommitted text independent of resize-driven viewport renders.
const widthDraft = ref<string | null>(null)
const width = computed(() => targetWidth.value || availableWidth.value)
const scale = computed(() => overview.value && width.value ? Math.min(1, availableWidth.value / width.value) : 1)
const choices = computed(() => [
  { width: 0, label: t('ui.previewViewport.fit') },
  { width: 375, label: t('ui.previewViewport.mobile') },
  { width: 768, label: t('ui.previewViewport.tablet') },
  { width: 1280, label: t('ui.previewViewport.desktop') },
])
const stageStyle = computed(() => !props.enabled || !availableWidth.value ? {} : {
  width: `${width.value}px`,
  height: `${Math.floor(availableHeight.value / scale.value)}px`,
  left: `${Math.max(0, (availableWidth.value - width.value * scale.value) / 2)}px`,
  transform: `scale(${scale.value})`,
})

watch([width, availableHeight], () => emit('resize'), { flush: 'post' })

function _onWidthInput(event: Event) {
  widthDraft.value = (event.target as HTMLInputElement).value
}

function _handleWidthChange(event: Event) {
  const input = event.target as HTMLInputElement
  const value = Number(input.value)
  if (Number.isFinite(value) && input.value.trim()) targetWidth.value = Math.max(240, Math.min(3840, Math.round(value)))
  widthDraft.value = null
  input.value = String(width.value)
}

let observer: ResizeObserver | undefined
onMounted(() => {
  if (!host.value || typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(entries => {
    const bounds = entries[0]?.contentRect
    // Hidden panes must keep their selected viewport and iframe dimensions.
    if (!bounds || bounds.width <= 0 || bounds.height <= 0) return
    availableWidth.value = Math.floor(bounds.width)
    availableHeight.value = Math.floor(bounds.height)
  })
  observer.observe(host.value)
})
onBeforeUnmount(() => observer?.disconnect())
</script>

<template>
  <div class="viewport" :class="{ 'viewport-enabled': enabled }">
    <div v-if="enabled" class="viewport-toolbar">
      <div class="viewport-presets" role="group" :aria-label="t('ui.previewViewport.presets')">
        <button v-for="choice in choices" :key="choice.width" type="button"
          :aria-pressed="targetWidth === choice.width" @click="targetWidth = choice.width">{{ choice.label }}</button>
      </div>
      <div class="viewport-details">
        <label class="viewport-width">
          {{ t('ui.previewViewport.width') }}
          <input :aria-label="t('ui.previewViewport.width')" data-search type="number" min="240" max="3840" step="1" :value="widthDraft ?? width" @input="_onWidthInput" @change="_handleWidthChange">
          <span>px</span>
        </label>
        <div class="viewport-presets" role="group" :aria-label="t('ui.previewViewport.zoom')">
          <button type="button" :aria-pressed="!overview" @click="overview = false">{{ t('ui.previewViewport.actualSize') }}</button>
          <button type="button" :aria-pressed="overview" @click="overview = true">{{ t('ui.previewViewport.overview') }}</button>
        </div>
        <span v-if="scale < 1" data-testid="preview-scale">{{ t('ui.previewViewport.scaled', { percent: Math.round(scale * 100) }) }}</span>
      </div>
    </div>
    <slot name="status" />
    <div ref="host" class="viewport-host" :class="{ 'viewport-scroll': enabled && !overview }">
      <div class="viewport-stage" :style="stageStyle"><slot /></div>
    </div>
  </div>
</template>

<style scoped>
.viewport { display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; }
.viewport-toolbar { flex: 0 0 auto; display: flex; flex-wrap: wrap; align-items: center; gap: .5rem 1rem; padding: .5rem .75rem; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }
.viewport-presets { display: flex; flex-wrap: wrap; gap: .25rem; }
.viewport-presets button { min-height: 44px; padding: .375rem .625rem; font-size: .75rem; color: var(--admin-muted); background: transparent; border: 1px solid transparent; border-radius: 6px; cursor: pointer; }
.viewport-presets button[aria-pressed="true"] { color: var(--admin-accent-text); background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.viewport-presets button:hover { color: var(--admin-fg); }
.viewport-presets button:focus-visible, .viewport-width input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.viewport-details { display: flex; flex-wrap: wrap; align-items: center; gap: .75rem; font-size: .75rem; color: var(--admin-muted); }
.viewport-width { display: flex; align-items: center; gap: .375rem; }
.viewport-width input { width: 5rem; min-height: 44px; box-sizing: border-box; border: 1px solid var(--admin-border); border-radius: 6px; color: var(--admin-fg); background: var(--admin-bg); padding: .375rem; font-variant-numeric: tabular-nums; }
.viewport-host { position: relative; flex: 1; min-height: 0; min-width: 0; overflow: hidden; background: var(--admin-bg); }
.viewport-scroll { overflow: auto; }
.viewport-stage { position: absolute; inset: 0 auto auto 0; display: flex; flex-direction: column; width: 100%; height: 100%; transform-origin: top left; }
</style>
