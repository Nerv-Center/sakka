<script setup lang="ts">
import { ref } from 'vue'
defineProps<{ mode: 'visual' | 'source'; disabled?: boolean }>()
const emit = defineEmits<{ command: [id: string]; mode: []; preview: []; remember: [] }>()
const insertOpen = ref(false)
function insert(id: string) { insertOpen.value = false; emit('command', id) }
</script>
<template>
  <div class="writing-toolbar" aria-label="Article toolbar" @pointerdown="emit('remember')" @keydown.esc="insertOpen = false">
    <div class="format-controls" role="toolbar" aria-label="Text formatting">
      <select aria-label="Paragraph style" :disabled="disabled" @change="emit('command', ($event.target as HTMLSelectElement).value)"><option value="paragraph">Paragraph</option><option value="h1">Heading 1</option><option value="h2">Heading 2</option><option value="h3">Heading 3</option></select>
      <span class="toolbar-rule" aria-hidden="true"></span>
      <button aria-label="Bold" title="Bold" :disabled="disabled" @mousedown.prevent @click="emit('command', 'bold')"><strong>B</strong></button>
      <button aria-label="Italic" title="Italic" :disabled="disabled" @mousedown.prevent @click="emit('command', 'italic')"><em>I</em></button>
      <button aria-label="Insert link" title="Insert link" :disabled="disabled" @mousedown.prevent @click="emit('command', 'link')"><span class="i-carbon-link" aria-hidden="true"></span></button>
      <button aria-label="Bulleted list" title="Bulleted list" :disabled="disabled" @mousedown.prevent @click="emit('command', 'ul')"><span class="i-carbon-list" aria-hidden="true"></span></button>
      <span class="toolbar-rule" aria-hidden="true"></span>
      <div class="menu-anchor">
        <button class="text-button" :aria-expanded="insertOpen" :disabled="disabled" @mousedown.prevent @click="insertOpen = !insertOpen"><span class="i-carbon-add" aria-hidden="true"></span>Insert<span class="i-carbon-chevron-down" aria-hidden="true"></span></button>
        <div v-if="insertOpen" class="insert-menu">
          <button @mousedown.prevent @click="insert('table')"><span class="i-carbon-table" aria-hidden="true"></span>Table</button>
          <button @mousedown.prevent @click="insert('quote')"><span class="i-carbon-quotes" aria-hidden="true"></span>Quote</button>
          <button @mousedown.prevent @click="insert('hr')"><span class="i-carbon-subtract" aria-hidden="true"></span>Divider</button>
          <button @mousedown.prevent @click="insert('codeblock')"><span class="i-carbon-code" aria-hidden="true"></span>Typst block</button>
          <button @mousedown.prevent @click="insert('linebreak')">Line break</button>
        </div>
      </div>
      <button aria-label="Undo" title="Undo" :disabled="disabled" @mousedown.prevent @click="emit('command', 'undo')"><span class="i-carbon-undo" aria-hidden="true"></span></button>
      <button aria-label="Redo" title="Redo" :disabled="disabled" @mousedown.prevent @click="emit('command', 'redo')"><span class="i-carbon-redo" aria-hidden="true"></span></button>
    </div>
    <div class="view-actions">
      <button class="text-button" @click="emit('preview')"><span class="i-carbon-view" aria-hidden="true"></span><span class="preview-label">Preview</span></button>
      <button class="text-button" :aria-pressed="mode === 'source'" @click="emit('mode')"><span class="i-carbon-code" aria-hidden="true"></span>{{ mode === 'source' ? 'Show writing' : 'Show Typst' }}</button>
    </div>
  </div>
</template>
<style scoped>
.writing-toolbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 12px; min-height: 54px; padding: 7px 27px; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }
.format-controls, .view-actions { display: flex; align-items: center; gap: 3px; }
button, select { display: inline-flex; align-items: center; justify-content: center; gap: 7px; min-width: 32px; min-height: 34px; padding: 5px 8px; border: 1px solid transparent; border-radius: 4px; background: transparent; color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
button:hover, button[aria-pressed='true'], select:hover { background: var(--admin-accent-soft); color: var(--admin-accent); }
button:focus-visible, select:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
button:disabled, select:disabled { opacity: .5; cursor: default; }
button span[class^='i-'] { display: inline-block; width: 16px; height: 16px; }
button strong, button em { font-size: 16px; }
select { width: 108px; padding-right: 0; background: var(--admin-surface); }
.toolbar-rule { width: 1px; height: 20px; margin-inline: 5px; background: var(--admin-border); }
.menu-anchor { position: relative; }
.insert-menu { position: absolute; z-index: 5; top: calc(100% + 5px); left: 0; width: 174px; padding: 5px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); box-shadow: 0 8px 24px #0002; }
.insert-menu button { display: flex; justify-content: flex-start; width: 100%; }
@media (max-width: 700px) { .writing-toolbar { padding: 6px 12px; gap: 3px; } .format-controls { flex-wrap: wrap; } button, select { min-width: 44px; min-height: 44px; } .view-actions { margin-left: auto; } .toolbar-rule { margin-inline: 2px; } select { width: 105px; } }
</style>