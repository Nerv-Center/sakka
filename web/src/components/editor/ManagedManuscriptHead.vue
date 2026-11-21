<script setup lang="ts">
import type { PostEditableMetadata } from '../../editor/visual/document-types'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
defineProps<{ metadata: PostEditableMetadata; category: string; readingMinutes: number }>()
const emit = defineEmits<{ edit: [patch: Partial<PostEditableMetadata>]; settings: []; history: [redo: boolean]; body: [] }>()
const { t } = usePostPageI18n()
function input(key: 'title' | 'summary', event: Event) {
  if ((event as InputEvent).isComposing) return
  const field = event.target as HTMLTextAreaElement
  // A title is one line: pasted or dropped line breaks become spaces.
  if (key === 'title' && /[\r\n]/.test(field.value)) {
    const flatten = (text: string) => text.replace(/\r\n|[\r\n]/g, ' ')
    const caret = flatten(field.value.slice(0, field.selectionStart)).length
    field.value = flatten(field.value); field.setSelectionRange(caret, caret)
  }
  emit('edit', { [key]: field.value })
}
function titleKey(event: KeyboardEvent) {
  if (event.key !== 'Enter' || event.isComposing) return
  event.preventDefault()
  emit('body')
}
function undo(event: KeyboardEvent) { if ((event.ctrlKey || event.metaKey) && ['z', 'y'].includes(event.key.toLowerCase())) { event.preventDefault(); emit('history', event.shiftKey || event.key.toLowerCase() === 'y') } }
</script>
<template>
  <header class="manuscript-head" @keydown="undo">
    <p class="article-kicker">{{ category }}</p>
    <textarea :value="metadata.title" class="article-title" rows="1" :aria-label="t('manuscript.title')" :placeholder="t('manuscript.titlePlaceholder')" spellcheck="true" @keydown="titleKey" @input="input('title', $event)" @compositionend="input('title', $event)"></textarea>
    <textarea :value="metadata.summary" class="article-summary" rows="2" :aria-label="t('manuscript.summary')" :placeholder="t('manuscript.summaryPlaceholder')" spellcheck="true" @input="input('summary', $event)" @compositionend="input('summary', $event)"></textarea>
    <div class="article-byline"><span v-if="metadata.byline">{{ t('manuscript.by', { byline: metadata.byline }) }}</span><span>{{ t('manuscript.readingTime', { n: readingMinutes }) }}</span><button @click="emit('settings')">{{ t('manuscript.settings') }}<span class="i-carbon-chevron-down" aria-hidden="true"></span></button></div>
    <div class="manuscript-rule"></div>
  </header>
</template>
<style scoped>
.manuscript-head { box-sizing: border-box; width: 100%; max-width: 820px; margin: 0 auto; padding: 52px 56px 0; }
.article-kicker { margin: 0 0 18px; color: var(--admin-accent); text-transform: uppercase; letter-spacing: .13em; font: 600 11px/1.5 ui-sans-serif, system-ui, sans-serif; }
textarea { box-sizing: border-box; display: block; width: 100%; resize: vertical; border: 0; padding: 0; background: transparent; color: var(--admin-fg); overflow-wrap: anywhere; }
textarea::placeholder { color: var(--admin-muted); opacity: .8; }
textarea:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 6px; }
.article-title { min-height: 55px; field-sizing: content; font: 600 clamp(30px, 3.5vw, 42px)/1.18 var(--admin-font-display); letter-spacing: -.025em; }
.article-summary { min-height: 50px; field-sizing: content; margin-top: 20px; color: var(--admin-muted); font: 17px/1.6 ui-sans-serif, system-ui, sans-serif; }
.article-byline { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 18px; margin-top: 24px; color: var(--admin-muted); font: 11px/1.5 ui-sans-serif, system-ui, sans-serif; }
.article-byline button { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; min-height: 34px; padding: 4px 0; border: 0; background: transparent; color: var(--admin-accent); font: inherit; cursor: pointer; }
.article-byline button span { display: inline-block; width: 12px; height: 12px; }
.article-byline button:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 3px; }
.manuscript-rule { margin: 26px 0 30px; border-top: 1px solid var(--admin-border); }
@media (max-width: 700px) { .manuscript-head { padding: 30px 20px 0; } .article-title { font-size: 32px; } .article-summary { font-size: 16px; } .article-byline button { min-height: 44px; } }
</style>