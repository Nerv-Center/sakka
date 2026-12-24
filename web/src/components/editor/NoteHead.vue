<script setup lang="ts">
import { computed, ref, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import { countWords } from '@/utils/word-count'
import type { PostStatus } from '@/api/generated'
import PostStatusPill from '@/components/content/PostStatusPill.vue'

const props = defineProps<{
  title: string
  tags: string[]
  body: string
  /** ISO-8601 string; null/empty when never saved. */
  updatedAt: string | null
  /** The user may not change the tags. */
  limited?: boolean
  /** The state of a page that a publish time hides from readers. */
  publishTime?: PostStatus | null
}>()

const emit = defineEmits<{
  'update:title': [v: string]
  'update:tags': [v: string[]]
  'navigate-to-tag': [tag: string]
}>()

const { t } = useI18n()
const { relative: formatRelative } = useUiDates()

const wordCount = computed(() => countWords(props.body))

const editedLabel = computed(() => {
  if (!props.updatedAt) return t('editor.notehead.editedNever')
  return t('editor.notehead.editedRelative', { time: formatRelative(props.updatedAt) })
})

// ── Title editing ──────────────────────────────────────────────────────────
const editingTitle = ref(false)
const titleDraft = ref('')
const titleInputEl = ref<HTMLInputElement | null>(null)

async function startTitleEdit() {
  titleDraft.value = props.title
  editingTitle.value = true
  await nextTick()
  titleInputEl.value?.focus()
  titleInputEl.value?.select()
}

function commitTitle() {
  if (!editingTitle.value) return
  if (titleDraft.value !== props.title) emit('update:title', titleDraft.value)
  editingTitle.value = false
}

function cancelTitle() {
  editingTitle.value = false
  titleDraft.value = props.title
}

// ── Tag chip editor ────────────────────────────────────────────────────────
const addingTag = ref(false)
const chipDraft = ref('')
const chipInputEl = ref<HTMLInputElement | null>(null)

async function startAddTag() {
  chipDraft.value = ''
  addingTag.value = true
  await nextTick()
  chipInputEl.value?.focus()
}

function commitTag() {
  const tag = chipDraft.value.trim().toLowerCase()
  if (!tag || props.tags.includes(tag)) {
    addingTag.value = false
    return
  }
  emit('update:tags', [...props.tags, tag])
  addingTag.value = false
}

function cancelTag() {
  addingTag.value = false
  chipDraft.value = ''
}

function removeTag(tag: string) {
  emit('update:tags', props.tags.filter(x => x !== tag))
}
</script>

<template>
  <section class="note-head" role="banner" aria-label="Note header">
    <!-- Title: read or edit -->
    <template v-if="editingTitle">
      <input
        ref="titleInputEl"
        data-testid="notehead-title-input"
        v-model="titleDraft"
        class="title title-input"
        @keydown.enter="commitTitle"
        @keydown.escape="cancelTitle"
        @blur="commitTitle"
      />
    </template>
    <h1
      v-else
      data-testid="notehead-title"
      class="title"
      :class="{ placeholder: !title }"
      tabindex="0"
      @click="startTitleEdit"
      @keydown.enter="startTitleEdit"
      @keydown.space.prevent="startTitleEdit"
    >{{ title || t('editor.head.untitled') }}</h1>

    <div data-testid="notehead-meta" class="meta">
      <span class="edited">{{ editedLabel }},</span>
      <span class="words">{{ t('editor.notehead.words', { n: wordCount }) }}</span>
      <PostStatusPill v-if="publishTime" class="publish-time" :status="publishTime" />
      <span class="tags" data-testid="notehead-tags">
        <span
          v-for="tag in tags"
          :key="tag"
          :data-testid="`notehead-tag-${tag}`"
          class="tag"
          @click="emit('navigate-to-tag', tag)"
        >
          #{{ tag }}
          <button
            :data-testid="`notehead-tag-remove-${tag}`"
            class="tag-remove"
            :disabled="limited"
            :aria-label="t('editor.head.removeTag', { tag })"
            @click.stop="removeTag(tag)"
          >×</button>
        </span>
        <template v-if="addingTag">
          <input
            ref="chipInputEl"
            data-testid="notehead-tag-input"
            v-model="chipDraft"
            class="tag-input"
            :placeholder="t('editor.head.tagPlaceholder')"
            @keydown.enter="commitTag"
            @keydown.escape="cancelTag"
            @blur="cancelTag"
          />
        </template>
        <button
          v-else
          data-testid="notehead-tag-add"
          class="tag tag-add"
          :disabled="limited"
          :aria-label="t('editor.head.addTag')"
          @click="startAddTag"
        ><span class="i-carbon-add" aria-hidden="true" />{{ t('editor.head.addTag') }}</button>
      </span>
    </div>
  </section>
</template>

<style scoped>
.note-head {
  background: var(--admin-bg);
  padding: 28px 56px 22px;
  position: relative;
  border-bottom: 1px solid var(--admin-border);
}
.title {
  font-family: var(--admin-font-display);
  font-size: 28px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--admin-fg);
  letter-spacing: -0.015em;
  margin: 0 -6px 8px;
  padding: 2px 6px;
  border-radius: 4px;
  cursor: text;
  transition: background-color 0.12s;
}
.title:hover, .title:focus-visible {
  background: var(--admin-accent-soft); outline: none;
}
.title.placeholder { color: var(--admin-muted); font-style: italic; }
.title-input {
  background: transparent;
  border: none;
  outline: none;
  width: 100%;
  font: inherit;
  color: inherit;
  letter-spacing: inherit;
}
.title-input:focus-visible { background: var(--admin-accent-soft); }

.meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 5px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 11.5px;
  color: var(--admin-muted);
}
.edited { font-variant-numeric: tabular-nums; }
.words { font-variant-numeric: tabular-nums; }
.publish-time { margin-left: 6px; }
.tags {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  margin-left: 6px;
}
.tag {
  display: inline-flex;
  align-items: center;
  font-size: 11px;
  color: var(--admin-accent-text);
  background: var(--admin-accent-soft);
  padding: 1.5px 8px;
  border-radius: 10px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.12s;
}
.tag:hover { background: var(--admin-accent-soft); filter: brightness(0.97); }
.tag-remove {
  background: transparent;
  border: none;
  margin-left: 4px;
  cursor: pointer;
  color: var(--admin-muted);
  font-size: 12px;
  padding: 0;
  line-height: 1;
}
.tag-remove:hover:not(:disabled) { color: var(--admin-danger-text); }
.tag-add {
  display: inline-flex; align-items: center; gap: 3px;
  background: transparent;
  color: var(--admin-muted);
  border: 1px dashed var(--admin-border);
  font-size: 10.5px;
  padding: 1px 8px;
}
.tag-add:hover:not(:disabled) { color: var(--admin-accent); border-color: var(--admin-accent); }
.tag-remove:disabled, .tag-add:disabled { opacity: .5; cursor: default; }
.tag-input {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  padding: 1.5px 10px;
  border-radius: 10px;
  font-size: 11px;
  color: var(--admin-accent);
  outline: none;
  width: 100px;
}
</style>
