<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
/**
 * `blockStyle` is the style of the block holding the caret: 'paragraph', 'h1' to 'h3', or '' for any other selection.
 * Bold and Italic wait for `textSelected`.
 */
const props = withDefaults(defineProps<{ mode: 'visual' | 'source'; disabled?: boolean; blockStyle?: string; textSelected?: boolean }>(), { disabled: false, blockStyle: 'paragraph', textSelected: true })
const emit = defineEmits<{ command: [id: string]; mode: []; preview: []; remember: [] }>()
const { t } = useWritingEditorI18n()
const insertOpen = ref(false), insertButton = ref<HTMLButtonElement>()
function format(id: 'bold' | 'italic') { if (props.textSelected) emit('command', id) }
function insert(id: string) { insertOpen.value = false; emit('command', id) }
// Pressing the Insert button leaves the focus in the text, so Escape is heard on the whole page while
// the menu is open. It closes the menu only, and the focus goes to the button that opened it.
function closeOnEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  event.preventDefault(); event.stopPropagation()
  insertOpen.value = false
  insertButton.value?.focus()
}
watch(insertOpen, open => {
  if (open) document.addEventListener('keydown', closeOnEscape, true)
  else document.removeEventListener('keydown', closeOnEscape, true)
})
onBeforeUnmount(() => document.removeEventListener('keydown', closeOnEscape, true))
// The control shows the caret's block, never the last choice: a change it makes arrives through `blockStyle`.
function chooseStyle(event: Event) {
  const select = event.target as HTMLSelectElement
  emit('command', select.value)
  select.value = props.blockStyle
}
</script>
<template>
  <div class="writing-toolbar" :aria-label="t('toolbar.label')" @pointerdown="emit('remember')">
    <div class="format-controls" role="toolbar" :aria-label="t('toolbar.formatting')">
      <select :value="blockStyle" :aria-label="t('toolbar.paragraphStyle')" :disabled="disabled" @change="chooseStyle"><option value="paragraph">{{ t('toolbar.paragraph') }}</option><option value="h1">{{ t('toolbar.heading1') }}</option><option value="h2">{{ t('toolbar.heading2') }}</option><option value="h3">{{ t('toolbar.heading3') }}</option></select>
      <span class="toolbar-rule" aria-hidden="true"></span>
      <!-- Not the disabled attribute: a press on a disabled button moves the focus out of the text. -->
      <button :aria-label="t('toolbar.bold')" :title="t('toolbar.bold')" :disabled="disabled" :aria-disabled="!textSelected || undefined" @mousedown.prevent @click="format('bold')"><strong aria-hidden="true">B</strong></button>
      <button :aria-label="t('toolbar.italic')" :title="t('toolbar.italic')" :disabled="disabled" :aria-disabled="!textSelected || undefined" @mousedown.prevent @click="format('italic')"><em aria-hidden="true">I</em></button>
      <button :aria-label="t('toolbar.insertLink')" :title="t('toolbar.insertLink')" :disabled="disabled" @mousedown.prevent @click="emit('command', 'link')"><span class="i-carbon-link" aria-hidden="true"></span></button>
      <button v-if="mode === 'visual'" class="text-button" :title="t('toolbar.image')" :disabled="disabled" @mousedown.prevent @click="emit('command', 'image')"><span class="i-carbon-image" aria-hidden="true"></span>{{ t('toolbar.image') }}</button>
      <button :aria-label="t('toolbar.bulletedList')" :title="t('toolbar.bulletedList')" :disabled="disabled" @mousedown.prevent @click="emit('command', 'ul')"><span class="i-carbon-list" aria-hidden="true"></span></button>
      <span class="toolbar-rule" aria-hidden="true"></span>
      <div class="menu-anchor">
        <button ref="insertButton" class="text-button" :aria-expanded="insertOpen" :disabled="disabled" @mousedown.prevent @click="insertOpen = !insertOpen"><span class="i-carbon-add" aria-hidden="true"></span>{{ t('toolbar.insert') }}<span class="i-carbon-chevron-down" aria-hidden="true"></span></button>
        <div v-if="insertOpen" class="insert-menu">
          <button @mousedown.prevent @click="insert('table')"><span class="i-carbon-table" aria-hidden="true"></span>{{ t('toolbar.table') }}</button>
          <button @mousedown.prevent @click="insert('quote')"><span class="i-carbon-quotes" aria-hidden="true"></span>{{ t('toolbar.quote') }}</button>
          <button @mousedown.prevent @click="insert('hr')"><span class="i-carbon-subtract" aria-hidden="true"></span>{{ t('toolbar.divider') }}</button>
          <button v-if="mode === 'visual'" @mousedown.prevent @click="insert('video')"><span class="i-carbon-video" aria-hidden="true"></span>{{ t('toolbar.video') }}</button>
          <button @mousedown.prevent @click="insert('codeblock')"><span class="i-carbon-code" aria-hidden="true"></span>{{ t('toolbar.typstBlock') }}</button>
          <button @mousedown.prevent @click="insert('linebreak')">{{ t('toolbar.lineBreak') }}</button>
        </div>
      </div>
      <button :aria-label="t('toolbar.undo')" :title="t('toolbar.undo')" :disabled="disabled" @mousedown.prevent @click="emit('command', 'undo')"><span class="i-carbon-undo" aria-hidden="true"></span></button>
      <button :aria-label="t('toolbar.redo')" :title="t('toolbar.redo')" :disabled="disabled" @mousedown.prevent @click="emit('command', 'redo')"><span class="i-carbon-redo" aria-hidden="true"></span></button>
    </div>
    <div class="view-actions">
      <button class="text-button" @click="emit('preview')"><span class="i-carbon-view" aria-hidden="true"></span><span class="preview-label">{{ t('toolbar.preview') }}</span></button>
      <button class="text-button" :aria-pressed="mode === 'source'" @click="emit('mode')"><span class="i-carbon-code" aria-hidden="true"></span>{{ mode === 'source' ? t('toolbar.showWriting') : t('toolbar.showTypst') }}</button>
    </div>
  </div>
</template>
<style scoped>
.writing-toolbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 12px; min-height: 54px; padding: 7px 27px; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }
.format-controls, .view-actions { display: flex; align-items: center; gap: 3px; }
button, select { display: inline-flex; align-items: center; justify-content: center; gap: 7px; min-width: 32px; min-height: 34px; padding: 5px 8px; border: 1px solid transparent; border-radius: 4px; background: transparent; color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
button:not([aria-disabled='true']):hover, button[aria-pressed='true'], select:hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
button:focus-visible, select:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
button:disabled, button[aria-disabled='true'], select:disabled { opacity: .5; cursor: default; }
button span[class^='i-'] { display: inline-block; width: 16px; height: 16px; }
button strong, button em { font-size: 16px; }
select { width: 108px; padding-right: 0; background: var(--admin-surface); }
.toolbar-rule { width: 1px; height: 20px; margin-inline: 5px; background: var(--admin-border); }
.menu-anchor { position: relative; }
.insert-menu { position: absolute; z-index: 5; top: calc(100% + 5px); left: 0; width: 174px; padding: 5px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); box-shadow: 0 8px 24px #0002; }
.insert-menu button { display: flex; justify-content: flex-start; width: 100%; }
@media (max-width: 700px) { .writing-toolbar { padding: 6px 12px; gap: 3px; } .format-controls { flex-wrap: wrap; } button, select { min-width: 44px; min-height: 44px; } .view-actions { margin-left: auto; } .toolbar-rule { margin-inline: 2px; } select { width: 105px; } }
</style>