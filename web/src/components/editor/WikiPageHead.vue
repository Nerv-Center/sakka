<script setup lang="ts">
import { computed, ref, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import { countWords } from '@/utils/word-count'
import type { PostStatus } from '@/api/generated'
import PostStatusPill from '@/components/content/PostStatusPill.vue'

interface Contributor {
  username: string
  displayName: string | null
}

interface Crumb {
  slug: string
  label: string
  current?: boolean
}

const props = withDefaults(defineProps<{
  title: string
  tags: string[]
  body: string
  /** ISO-8601 string; null/empty when never saved. */
  updatedAt: string | null
  /** The user may not change the tags. */
  limited?: boolean
  /** The state of a page that a publish time hides from readers. */
  publishTime?: PostStatus | null
  /** Last editor (identity + display name); null when not yet tracked. */
  editedBy?: Contributor | null
  /** Hierarchy crumbs ordered root → current. */
  breadcrumbs?: Crumb[]
  /** Avatar stack data (the post's contributors). */
  contributors?: Contributor[]
}>(), {
  editedBy: null,
  breadcrumbs: () => [],
  contributors: () => [],
})

const emit = defineEmits<{
  'update:title': [v: string]
  'update:tags': [v: string[]]
  'navigate-to-tag': [tag: string]
  'navigate-to-crumb': [slug: string]
  'navigate-to-author': [username: string]
}>()

const { t } = useI18n()
const { relative: formatRelative } = useUiDates()

const wordCount = computed(() => countWords(props.body))

const editedLabel = computed(() => {
  if (!props.updatedAt) return t('editor.wikihead.editedNever')
  return t('editor.wikihead.editedRelative', { time: formatRelative(props.updatedAt) })
})

// Cap the avatar stack so the title row doesn't get crowded. Overflow
// collapses into a +N chip. Not done yet: a contributor popover.
const MAX_AVATARS = 4
const visibleContributors = computed(() => props.contributors.slice(0, MAX_AVATARS))
const overflowCount = computed(() =>
  props.contributors.length > MAX_AVATARS ? props.contributors.length - MAX_AVATARS : 0,
)

function initials(c: Contributor): string {
  const source = c.displayName || c.username
  return source.slice(0, 2).toUpperCase()
}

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

function onCrumbClick(c: Crumb) {
  if (c.current) return
  emit('navigate-to-crumb', c.slug)
}

const editedByLabel = computed(() => {
  if (!props.editedBy) return ''
  return props.editedBy.displayName || props.editedBy.username
})

function onAuthorClick() {
  if (props.editedBy) emit('navigate-to-author', props.editedBy.username)
}
</script>

<template>
  <section class="wiki-head" role="banner" aria-label="Wiki page header">
    <!-- Breadcrumb row — the ancestor chain (current page last). Hidden for
         top-level pages, where it would just duplicate the title below. -->
    <div
      v-if="breadcrumbs.length > 0"
      data-testid="wikihead-crumbs"
      class="crumbs"
    >
      <template v-for="(c, i) in breadcrumbs" :key="c.slug">
        <span
          :data-testid="`wikihead-crumb-${c.slug}`"
          class="crumb"
          :class="{ current: c.current }"
          :tabindex="c.current ? -1 : 0"
          @click="onCrumbClick(c)"
          @keydown.enter="onCrumbClick(c)"
        >{{ c.label }}</span>
        <span v-if="i < breadcrumbs.length - 1" class="sep">›</span>
      </template>
    </div>

    <!-- Title row: serif display + optional contributor stack on the right -->
    <div class="title-row">
      <template v-if="editingTitle">
        <input
          ref="titleInputEl"
          data-testid="wikihead-title-input"
          v-model="titleDraft"
          class="title title-input"
          @keydown.enter="commitTitle"
          @keydown.escape="cancelTitle"
          @blur="commitTitle"
        />
      </template>
      <h1
        v-else
        data-testid="wikihead-title"
        class="title"
        :class="{ placeholder: !title }"
        tabindex="0"
        @click="startTitleEdit"
        @keydown.enter="startTitleEdit"
        @keydown.space.prevent="startTitleEdit"
      >{{ title || t('editor.wikihead.untitled') }}</h1>

      <div
        v-if="contributors.length > 0"
        data-testid="wikihead-contributors"
        class="contributors"
        :aria-label="t('editor.wikihead.contributorsLabel')"
      >
        <button
          v-for="c in visibleContributors"
          :key="c.username"
          :data-testid="`wikihead-contrib-${c.username}`"
          class="contrib"
          :title="c.displayName || c.username"
          @click="emit('navigate-to-author', c.username)"
        >{{ initials(c) }}</button>
        <span
          v-if="overflowCount > 0"
          data-testid="wikihead-contrib-more"
          class="contrib more"
          :title="t('editor.wikihead.moreContributors', { n: overflowCount })"
        >{{ t('editor.wikihead.moreContributors', { n: overflowCount }) }}</span>
      </div>
    </div>

    <!-- Meta row -->
    <div data-testid="wikihead-meta" class="meta">
      <span class="edited">{{ editedLabel }},</span>
      <template v-if="editedBy">
        <span>
          <a
            data-testid="wikihead-edited-by"
            class="edited-by"
            href="#"
            @click.prevent="onAuthorClick"
          >{{ t('editor.wikihead.editedBy', { author: editedByLabel }) }}</a>,
        </span>
      </template>
      <span class="words">{{ t('editor.wikihead.words', { n: wordCount }) }}</span>
      <PostStatusPill v-if="publishTime" class="publish-time" :status="publishTime" />
      <span class="tags" data-testid="wikihead-tags">
        <span
          v-for="tag in tags"
          :key="tag"
          :data-testid="`wikihead-tag-${tag}`"
          class="tag"
          @click="emit('navigate-to-tag', tag)"
        >
          #{{ tag }}
          <button
            :data-testid="`wikihead-tag-remove-${tag}`"
            class="tag-remove"
            :disabled="limited"
            :aria-label="t('editor.head.removeTag', { tag })"
            @click.stop="removeTag(tag)"
          >×</button>
        </span>
        <template v-if="addingTag">
          <input
            ref="chipInputEl"
            data-testid="wikihead-tag-input"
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
          data-testid="wikihead-tag-add"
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
.wiki-head {
  background: var(--admin-bg);
  padding: 24px 56px 22px;
  position: relative;
  border-bottom: 1px solid var(--admin-border);
}

/* Breadcrumb row */
.crumbs {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: var(--admin-muted);
  margin-bottom: 14px;
  min-height: 16px;
}
.crumbs.placeholder {
  color: var(--admin-muted);
  font-style: italic;
  font-size: 11px;
}
.crumb {
  color: var(--admin-muted);
  cursor: pointer;
  text-decoration: none;
  border-radius: 3px;
  padding: 0 2px;
}
.crumb:hover, .crumb:focus-visible {
  color: var(--admin-accent-text);
  outline: none;
  background: var(--admin-accent-soft);
}
.crumb.current {
  color: var(--admin-fg);
  font-weight: 500;
  cursor: default;
}
.crumb.current:hover, .crumb.current:focus-visible {
  color: var(--admin-fg);
  background: transparent;
}
.crumbs .sep {
  color: var(--admin-border);
  font-size: 10px;
}

/* Title row + contributor stack */
.title-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 10px;
}
.title {
  font-family: var(--admin-font-display);
  font-size: 28px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--admin-fg);
  letter-spacing: -0.015em;
  margin: 0 -6px;
  padding: 2px 6px;
  border-radius: 4px;
  cursor: text;
  transition: background-color 0.12s;
  flex: 1;
  min-width: 0;
}
.title:hover, .title:focus-visible {
  background: var(--admin-accent-soft);
  outline: none;
}
.title.placeholder {
  color: var(--admin-muted);
  font-style: italic;
}
.title-input {
  background: var(--admin-accent-soft);
  border: none;
  outline: 1px solid var(--admin-accent);
  width: 100%;
  font: inherit;
  /* Pin to the fg token: `inherit` resolved to an ancestor colour that's
     invisible on the accent-soft background in dark mode. */
  color: var(--admin-fg);
  letter-spacing: inherit;
}

.contributors {
  display: flex;
  align-items: center;
  margin-top: 6px;
  flex-shrink: 0;
}
.contrib {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  border: 1.5px solid var(--admin-bg);
  background: var(--admin-accent-soft);
  color: var(--admin-accent-fg);
  font-size: 10px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  margin-left: -6px;
  padding: 0;
  cursor: pointer;
  font-family: inherit;
  transition: transform 0.12s, filter 0.12s;
}
button.contrib:hover, button.contrib:focus-visible {
  transform: scale(1.08);
  filter: brightness(1.05);
  outline: none;
}
.contrib:first-child { margin-left: 0; }
.contrib.more {
  background: var(--admin-border);
  color: var(--admin-muted);
  font-size: 9.5px;
  cursor: default;
}

/* Meta row — identical visual to NoteHead */
.meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 5px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 11.5px;
  color: var(--admin-muted);
}
.edited, .words { font-variant-numeric: tabular-nums; }
.sep { color: var(--admin-border); }
.edited-by {
  color: var(--admin-accent-fg);
  font-weight: 500;
  text-decoration: none;
}
.edited-by:hover { text-decoration: underline; }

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
.tag:hover { filter: brightness(0.97); }
.tag-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: none;
  margin-left: 4px;
  cursor: pointer;
  color: var(--admin-muted);
  font-size: 14px;
  line-height: 1;
  padding: 0;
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
