<script setup lang="ts">
// The controls of a selected picture: each one emits a change of its own argument, and only for a new value.
import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import type { MediaChange, MediaControlState } from '../../editor/visual/media-edit'
import { modKey } from '../../editor/visual/tiptap-adapter'
import SegmentedControl, { type SegmentOption } from '../ui/SegmentedControl.vue'
import RangeSlider from '../ui/RangeSlider.vue'

const props = defineProps<{ state: MediaControlState; anchor: DOMRect }>()
const emit = defineEmits<{ change: [change: MediaChange]; replace: []; remove: []; close: []; undo: []; redo: [] }>()
const { t } = useWritingEditorI18n()

const PANEL_WIDTH = 280, MARGIN = 16, GAP = 16
const SNAPS = [25, 50, 75, 100]
const panel = ref<HTMLElement>(), height = ref(0)
const name = computed(() => props.state.name.slice(props.state.name.lastIndexOf('/') + 1))

/**
 * One control's shown value. A value the writer chose stays shown until `state` reports it or `reset()`
 * runs; until then a different `state` value, such as an earlier change landing, does not replace it.
 */
function control<T>(read: () => T) {
  const shown = ref(read()) as Ref<T>
  let pending: { value: T } | undefined
  watch(read, value => { if (!pending || pending.value === value) { pending = undefined; shown.value = value } })
  return { shown,
    /** Emits `change` for a value that differs from the last one chosen, or from `state` when none is pending. */
    commit(value: T, change: MediaChange) {
      if (value === (pending ? pending.value : read())) return
      pending = { value }; shown.value = value
      emit('change', change)
    },
    reset() { pending = undefined; shown.value = read() } }
}
const align = control(() => props.state.align), fit = control(() => props.state.fit), scaling = control(() => props.state.scaling)
// A width the slider cannot show, a length or `auto`, is drawn at the full column, as the writing view draws it.
const width = control(() => props.state.widthPercent ?? 100)
const alt = control(() => props.state.alt), caption = control(() => props.state.caption)
const widthValue = width.shown, altText = alt.shown, captionText = caption.shown

const aligns = computed<SegmentOption[]>(() => [
  { value: 'left', label: t('imageControls.left'), icon: 'i-carbon-text-align-left' },
  { value: 'center', label: t('imageControls.centre'), icon: 'i-carbon-text-align-center' },
  { value: 'right', label: t('imageControls.right'), icon: 'i-carbon-text-align-right' },
])
const fits = computed<SegmentOption[]>(() => [
  { value: 'contain', label: t('imageControls.contain') }, { value: 'cover', label: t('imageControls.cover') }, { value: 'stretch', label: t('imageControls.stretch') },
])
const scalings = computed<SegmentOption[]>(() => [{ value: 'smooth', label: t('imageControls.smooth') }, { value: 'pixelated', label: t('imageControls.pixelated') }])

/** Shows `state` again in every control, dropping the values the writer chose. */
function reset() { for (const item of [align, fit, scaling, width, alt, caption]) item.reset() }
defineExpose({ reset })

/** Right of the picture, then left of it, then below it; always inside the viewport. */
const position = computed(() => {
  const anchor = props.anchor, viewportWidth = window.innerWidth, viewportHeight = window.innerHeight
  let left = anchor.left, top = anchor.bottom + GAP
  if (anchor.right + GAP + PANEL_WIDTH <= viewportWidth - MARGIN) { left = anchor.right + GAP; top = anchor.top }
  else if (anchor.left - GAP - PANEL_WIDTH >= MARGIN) { left = anchor.left - GAP - PANEL_WIDTH; top = anchor.top }
  const clamp = (value: number, max: number) => Math.max(MARGIN, Math.min(value, max))
  return { left: `${clamp(left, viewportWidth - MARGIN - PANEL_WIDTH)}px`, top: `${clamp(top, viewportHeight - MARGIN - height.value)}px` }
})
let resizes: ResizeObserver | undefined
onMounted(() => {
  const element = panel.value
  if (!element) return
  height.value = element.offsetHeight
  if (typeof ResizeObserver === 'undefined') return
  resizes = new ResizeObserver(() => { height.value = element.offsetHeight })
  resizes.observe(element)
})
onBeforeUnmount(() => resizes?.disconnect())

const PLAIN_INPUTS = new Set(['range', 'button', 'checkbox', 'radio'])
/** Undo and redo outside the text fields act on the document; the text fields keep their own undo. */
function handleKeydown(event: KeyboardEvent) {
  const target = event.target
  if (target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && !PLAIN_INPUTS.has(target.type))) return
  const key = event.key.toLowerCase()
  const action = modKey(event) && !event.altKey && key === 'z' ? (event.shiftKey ? 'redo' : 'undo')
    : event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey && key === 'y' ? 'redo' : undefined
  if (!action) return
  event.preventDefault()
  if (action === 'undo') emit('undo'); else emit('redo')
}
</script>

<template>
  <div ref="panel" class="image-controls" role="group" :aria-label="name" :style="position" @keydown.esc.stop="emit('close')" @keydown="handleKeydown">
    <div class="image-controls-head">
      <span class="image-controls-name" :title="state.name">{{ name }}</span>
      <button type="button" class="image-controls-close" :aria-label="t('imageControls.close')" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button>
    </div>
    <div class="image-controls-body">
      <div class="image-controls-row">
        <span>{{ t('imageControls.align') }}</span>
        <SegmentedControl :model-value="align.shown.value" :options="aligns" :aria-label="t('imageControls.align')" @update:model-value="value => align.commit(value as MediaControlState['align'], { name: 'align', value: value as MediaControlState['align'] })" />
      </div>
      <div class="image-controls-row">
        <span>{{ t('imageControls.fit') }}</span>
        <SegmentedControl :model-value="fit.shown.value" :options="fits" :aria-label="t('imageControls.fit')" @update:model-value="value => fit.commit(value as MediaControlState['fit'], { name: 'fit', value: value as MediaControlState['fit'] })" />
      </div>
      <RangeSlider v-model="widthValue" :min="1" :max="100" :step="1" unit="%" :snaps="SNAPS" :label="t('imageControls.width')" :range-error="t('imageControls.widthRange')" :step-error="t('imageControls.widthStep')" :aria-label="t('imageControls.width')" compact @change="percent => width.commit(percent, { name: 'width', percent })" />
      <div class="image-controls-row">
        <span>{{ t('imageControls.scaling') }}</span>
        <SegmentedControl :model-value="scaling.shown.value" :options="scalings" :aria-label="t('imageControls.scaling')" @update:model-value="value => scaling.commit(value as MediaControlState['scaling'], { name: 'scaling', value: value as MediaControlState['scaling'] })" />
      </div>
      <label class="image-controls-field">{{ t('imageControls.alt') }}<input v-model="altText" type="text" @change="alt.commit(altText, { name: 'alt', text: altText })"></label>
      <label class="image-controls-field">{{ t('imageControls.caption') }}<input v-model="captionText" type="text" @change="caption.commit(captionText, { name: 'caption', text: captionText })"></label>
      <div class="image-controls-actions">
        <button type="button" @click="emit('replace')">{{ t('imageControls.replace') }}</button>
        <button type="button" class="danger-text" @click="emit('remove')">{{ t('imageControls.remove') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.image-controls { position: fixed; z-index: 100; box-sizing: border-box; width: 280px; max-height: calc(100dvh - 32px); overflow-x: hidden; overflow-y: auto; border: 1px solid var(--admin-border); border-radius: 12px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 20px 25px -5px #0000001a, 0 8px 10px -6px #0000001a; font: 12px/1.5 ui-sans-serif, system-ui, sans-serif; }
.image-controls-head { display: flex; align-items: center; padding: 8px 12px; border-bottom: 1px solid var(--admin-border); background: var(--admin-bg); }
.image-controls-name { flex: 1; min-width: 0; overflow: hidden; color: var(--admin-muted); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.image-controls-close { display: grid; place-items: center; width: 20px; height: 20px; padding: 0; border: 0; border-radius: 3px; background: none; color: var(--admin-muted); cursor: pointer; }
.image-controls-close span { width: 12px; height: 12px; }
.image-controls-close:hover { background: var(--admin-accent-soft); }
.image-controls-body { display: grid; gap: 12px; padding: 12px; }
.image-controls-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.image-controls-row > span { color: var(--admin-muted); }
.image-controls-row :deep(.seg) { border-radius: 6px; }
.image-controls-row :deep(.seg-btn) { display: inline-flex; align-items: center; padding: 4px 10px; font-size: 10px; }
.image-controls-row :deep(.seg-btn-active) { background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 500; }
.image-controls-row :deep(.seg-btn span) { width: 13px; height: 13px; }
.image-controls :deep(.rs-compact .rs-label) { color: var(--admin-muted); font-size: 12px; font-weight: 400; letter-spacing: normal; text-transform: none; }
.image-controls-field { display: grid; gap: 4px; color: var(--admin-muted); }
.image-controls-field input { box-sizing: border-box; width: 100%; min-height: 32px; padding: 5px 9px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; }
.image-controls-actions { display: flex; gap: 8px; padding-top: 10px; border-top: 1px solid var(--admin-border); }
.image-controls-actions button { display: inline-flex; flex: 1; align-items: center; justify-content: center; min-height: 32px; padding: 4px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; cursor: pointer; }
.image-controls-actions .danger-text { color: var(--admin-danger); }
.image-controls button:focus-visible, .image-controls input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@media (max-width: 700px) {
  .image-controls-actions button, .image-controls-field input { min-height: 44px; }
  .image-controls-close { width: 44px; height: 44px; }
}
</style>
