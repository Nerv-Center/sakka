<script setup lang="ts">
import { ref } from 'vue'
import TypstToolbar from './TypstToolbar.vue'
import SelectionFormatBar from './SelectionFormatBar.vue'
import SlashCommandPopover from './SlashCommandPopover.vue'

defineProps<{
  /** Whether to show preview pane (drives slot visibility in caller) */
  showPreview: boolean
  /** Whether in focus mode (chrome hidden) */
  focused: boolean
}>()

const emit = defineEmits<{
  'insert-snippet': [id: string]
  'selection-format': [id: string]
}>()

// Selection format bar state
const selBarVisible = ref(false)
const selBarTop = ref(0)
const selBarLeft = ref(0)

// Slash command state
const slashVisible = ref(false)
const slashQuery = ref('')
const slashTop = ref(0)
const slashLeft = ref(0)

function handleInsert(id: string) {
  emit('insert-snippet', id)
}

function handleSelectionFormat(id: 'bold' | 'italic' | 'strike' | 'code' | 'link') {
  emit('selection-format', id)
  selBarVisible.value = false
}

function handleSlashPick(id: string) {
  emit('insert-snippet', id)
  slashVisible.value = false
}

defineExpose({
  showSelectionBar(top: number, left: number) {
    selBarTop.value = top
    selBarLeft.value = left
    selBarVisible.value = true
  },
  hideSelectionBar() { selBarVisible.value = false },
  showSlash(top: number, left: number, query: string) {
    slashTop.value = top
    slashLeft.value = left
    slashQuery.value = query
    slashVisible.value = true
  },
  hideSlash() { slashVisible.value = false },
  setSlashQuery(q: string) { slashQuery.value = q },
})
</script>

<template>
  <div class="editor-tab">
    <TypstToolbar v-if="!focused" @insert="handleInsert" />

    <div class="editor-body">
      <slot name="editor-pane" />
      <slot name="preview-pane" />
    </div>

    <SelectionFormatBar
      :visible="selBarVisible"
      :top="selBarTop"
      :left="selBarLeft"
      @format="handleSelectionFormat"
    />

    <SlashCommandPopover
      :visible="slashVisible"
      :query="slashQuery"
      :top="slashTop"
      :left="slashLeft"
      @pick="handleSlashPick"
      @dismiss="slashVisible = false"
    />
  </div>
</template>

<style scoped>
/* EditorTab is a companion above the actual editor body (sibling, not wrapper).
   It must size to its content (TypstToolbar height + empty slot divs).
   Floating bars use position:fixed and don't impact layout. */
.editor-tab { display: flex; flex-direction: column; flex-shrink: 0; overflow: visible; }
.editor-body { display: flex; }
</style>
