<script setup lang="ts">
import { computed } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import type { EditorPreview } from '../../editor/visual/editor-host'

/** `title` names the frame; the writing editor's preview title when not given. */
const props = defineProps<{ preview: EditorPreview; title?: string }>()
const { t } = useWritingEditorI18n()
const frameTitle = computed(() => props.title ?? t('preview.title'))
// A host that renders pages shows an empty box the page's size until its page arrives, rather than the unstyled body first.
const awaitingPage = computed(() => !!props.preview.frame && (props.preview.state.value.status === 'stale' || props.preview.state.value.status === 'loading'))
</script>
<template>
  <iframe v-if="preview.frame?.value" class="article-preview" :title="frameTitle" :src="preview.frame.value" sandbox="allow-scripts" referrerpolicy="no-referrer"></iframe>
  <div v-else-if="awaitingPage" class="article-preview" aria-hidden="true"></div>
  <iframe v-else-if="preview.html.value" class="article-preview" :title="frameTitle" sandbox="" referrerpolicy="no-referrer" :srcdoc="preview.html.value"></iframe>
</template>
