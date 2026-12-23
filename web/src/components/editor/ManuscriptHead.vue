<script setup lang="ts">
import { computed, ref, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocale } from '@/composables/useLocale'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import type { EditorPostStatus } from '@/composables/useEditorState'

const props = defineProps<{
  postId: number | null
  space: string
  category: string
  slug: string
  title: string
  summary: string
  tags: string[]
  publishedAt: string
  wordCount: number
  status: EditorPostStatus
  /** The publish time of a blocked schedule; it takes the place of the status. */
  blockedTime: string | null
  /** The user may change only the title here. */
  limited?: boolean
}>()

const emit = defineEmits<{
  'update:title': [v: string]
  'update:summary': [v: string]
  'update:tags': [v: string[]]
  duplicate: []
  delete: []
}>()

const { t, n } = useI18n()
const { formatDate } = useLocale()
const scheduleBlockedLabel = useScheduleBlockedLabel()

// Kicker shows the post's #N identifier when available. The space/category
// breadcrumb that used to live here moved to the TopBar (single source of truth).
const kickerText = computed(() => (props.postId != null ? `#${props.postId}` : ''))

const formattedDate = computed(() => {
  if (!props.publishedAt) return ''
  if (Number.isNaN(new Date(props.publishedAt).getTime())) return props.publishedAt
  try { return formatDate(props.publishedAt).toUpperCase() } catch { return props.publishedAt }
})

const formattedWordCount = computed(() => {
  try { return n(props.wordCount) } catch { return String(props.wordCount) }
})

const statusLabel = computed(() => {
  if (props.blockedTime) return scheduleBlockedLabel(props.blockedTime).toUpperCase()
  return t(props.status === 'invalidPublishAt' ? 'content.postTable.statusInvalidPublishAt' : `editor.head.status.${props.status}`).toUpperCase()
})
const statusColor = computed(() => props.blockedTime ? 'var(--admin-warning-text)' : ({
  draft: 'var(--admin-muted)',
  scheduled: 'var(--admin-warning)',
  published: 'var(--admin-success-text)',
  invalidPublishAt: 'var(--admin-warning-text)',
}[props.status]))

// ── Title editing ─────────────────────────────────────────────────────────────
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

// ── Dek (summary) editing ─────────────────────────────────────────────────────
const editingDek = ref(false)
const dekDraft = ref('')
const dekInputEl = ref<HTMLInputElement | null>(null)

async function startDekEdit() {
  if (props.limited) return
  dekDraft.value = props.summary
  editingDek.value = true
  await nextTick()
  dekInputEl.value?.focus()
  dekInputEl.value?.select()
}

function commitDek() {
  if (!editingDek.value) return
  if (dekDraft.value !== props.summary) emit('update:summary', dekDraft.value)
  editingDek.value = false
}

function cancelDek() {
  editingDek.value = false
  dekDraft.value = props.summary
}

// ── Tag chip editor ───────────────────────────────────────────────────────────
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

// ── ⋯ menu ────────────────────────────────────────────────────────────────────
const menuOpen = ref(false)

function handleDuplicate() {
  emit('duplicate')
  menuOpen.value = false
}

function handleDelete() {
  emit('delete')
  menuOpen.value = false
}
</script>

<template>
  <section class="head" role="banner" aria-label="Post header">
    <div v-if="kickerText" data-testid="head-kicker" class="kicker">{{ kickerText }}</div>

    <!-- Title: read or edit -->
    <template v-if="editingTitle">
      <input
        ref="titleInputEl"
        data-testid="head-title-input"
        v-model="titleDraft"
        class="title title-input"
        @keydown.enter="commitTitle"
        @keydown.escape="cancelTitle"
        @blur="commitTitle"
      />
    </template>
    <h1
      v-else
      data-testid="head-title"
      class="title"
      tabindex="0"
      @click="startTitleEdit"
      @keydown.enter="startTitleEdit"
      @keydown.space.prevent="startTitleEdit"
    >{{ title || t('editor.head.untitled') }}</h1>

    <!-- Dek (summary): read or edit -->
    <template v-if="editingDek">
      <input
        ref="dekInputEl"
        data-testid="head-dek-input"
        v-model="dekDraft"
        class="dek dek-input"
        @keydown.enter="commitDek"
        @keydown.escape="cancelDek"
        @blur="commitDek"
      />
    </template>
    <p
      v-else
      data-testid="head-dek"
      class="dek"
      :class="{ placeholder: !summary }"
      :tabindex="limited ? undefined : 0"
      :aria-disabled="limited || undefined"
      @click="startDekEdit"
      @keydown.enter="startDekEdit"
      @keydown.space.prevent="startDekEdit"
    >{{ summary || t('editor.head.addSummary') }}</p>

    <div data-testid="head-dateline" class="dateline">
      <span v-if="formattedDate">{{ formattedDate }},</span>
      <span>{{ formattedWordCount }} {{ t('editor.head.words') }},</span>
      <span class="status" :style="{ color: statusColor }">{{ statusLabel }}</span>
    </div>

    <div class="chips" data-testid="head-chips">
      <span
        v-for="tag in tags"
        :key="tag"
        :data-testid="`head-chip-${tag}`"
        class="chip"
      >
        {{ tag }}
        <button
          :data-testid="`head-chip-remove-${tag}`"
          class="chip-remove"
          :disabled="limited"
          :aria-label="t('editor.head.removeTag', { tag })"
          @click="emit('update:tags', tags.filter(x => x !== tag))"
        >×</button>
      </span>
      <template v-if="addingTag">
        <input
          ref="chipInputEl"
          data-testid="head-chip-input"
          v-model="chipDraft"
          class="chip-input"
          :placeholder="t('editor.head.tagPlaceholder')"
          @keydown.enter="commitTag"
          @keydown.escape="cancelTag"
          @blur="cancelTag"
        />
      </template>
      <button
        v-else
        data-testid="head-chip-add"
        class="chip chip-add"
        :disabled="limited"
        :aria-label="t('editor.head.addTag')"
        @click="startAddTag"
      >+</button>
    </div>
    <!-- ⋯ menu trigger -->
    <button
      data-testid="head-menu-trigger"
      class="head-menu-trigger"
      :aria-label="t('editor.head.moreActions')"
      @click="menuOpen = !menuOpen"
    >⋯</button>

    <!-- ⋯ menu dropdown -->
    <div v-if="menuOpen" class="head-menu" @click.stop>
      <button data-testid="head-menu-duplicate" @click="handleDuplicate">{{ t('editor.head.menu.duplicate') }}</button>
      <button data-testid="head-menu-delete" class="danger" :disabled="limited" @click="handleDelete">{{ t('editor.head.menu.delete') }}</button>
    </div>
  </section>
</template>

<style scoped>
.head {
  background: var(--admin-bg);
  padding: 28px 56px 22px;
  position: relative;
  border-bottom: 1px solid var(--admin-border);
}
.kicker {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: var(--admin-muted);
  letter-spacing: 0.16em;
  text-transform: uppercase;
  margin-bottom: 6px;
}
.title {
  font-family: var(--admin-font-display);
  font-size: 30px;
  font-weight: 600;
  line-height: 1.12;
  color: var(--admin-fg);
  letter-spacing: -0.012em;
  /* Padding + negative margin lets the hover/edit bg have breathing room
     without shifting the text's visible left edge. */
  margin: 0 -6px 8px;
  padding: 2px 6px;
  border-radius: 4px;
  cursor: text;
  transition: background-color 0.12s;
}
.title:hover, .title:focus-visible { background: var(--admin-accent-soft); outline: none; }
.title-input {
  background: transparent;
  border: none;
  outline: none;
  width: 100%;
}
.title-input:focus-visible {
  /* Subtle keyboard-only focus hint — mouse users get the cursor + hover state. */
  background: var(--admin-accent-soft);
}
.dek {
  font-family: var(--admin-font-display);
  font-style: italic;
  font-size: 15px;
  color: var(--admin-muted);
  line-height: 1.5;
  margin: 0 -6px 14px;
  padding: 2px 6px;
  border-radius: 4px;
  max-width: calc(60ch + 12px);
  cursor: text;
  transition: background-color 0.12s;
}
.dek:hover:not([aria-disabled]), .dek:focus-visible { background: var(--admin-accent-soft); outline: none; }
.dek[aria-disabled] { opacity: .5; cursor: default; }
.dek.placeholder { color: var(--admin-muted); }
.dek-input {
  background: transparent;
  border: none;
  outline: none;
  width: 100%;
  display: block;
}
.dek-input:focus-visible { background: var(--admin-accent-soft); }
.dateline {
  font-family: 'JetBrains Mono', monospace;
  font-size: 10px;
  color: var(--admin-muted);
  letter-spacing: 0.08em;
  display: flex;
  gap: 0 6px;
  flex-wrap: wrap;
}
.dateline .status { font-weight: 600; }
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 10px;
  align-items: center;
}
.chip {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  padding: 2px 10px;
  border-radius: 12px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 11px;
  color: var(--admin-accent);
}
.chip-remove {
  background: transparent;
  border: none;
  margin-left: 4px;
  cursor: pointer;
  color: var(--admin-muted);
  font-size: 12px;
  padding: 0;
}
.chip-remove:hover:not(:disabled) { color: var(--admin-danger-text); }
.chip-add {
  background: transparent;
  color: var(--admin-muted);
  cursor: pointer;
  border: 1px dashed var(--admin-border);
}
.chip-remove:disabled, .chip-add:disabled, .head-menu button:disabled { opacity: .5; cursor: default; }
/* On narrow screens the chips scroll, which clips what overflows them, so the
   focus ring is drawn inside the button. */
.chip-add:focus-visible { outline-offset: -2px; }
.chip-input {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  padding: 2px 10px;
  border-radius: 12px;
  font-family: ui-sans-serif;
  font-size: 11px;
  color: var(--admin-accent);
  outline: none;
  width: 90px;
}
.head-menu-trigger {
  position: absolute;
  bottom: 14px;
  right: 16px;
  background: transparent;
  border: none;
  cursor: pointer;
  color: var(--admin-muted);
  font-size: 16px;
  padding: 0 6px;
}
.head-menu-trigger:hover { color: var(--admin-accent); }
@media (max-width: 699px) {
  .head { padding: 18px 16px 12px; display: grid; grid-template-columns: auto minmax(0, 1fr); column-gap: 10px; flex-shrink: 0; }
  .title { grid-column: 1 / -1; font-size: 24px; line-height: 1.25; overflow-wrap: anywhere; }
  h1.title { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .kicker, .dek, .dateline > :not(.status) { display: none; }
  .dateline { align-items: center; letter-spacing: normal; }
  .chips { flex-wrap: nowrap; overflow-x: auto; margin-top: 0; margin-right: 32px; min-width: 0; scrollbar-width: thin; }
  .chip { flex-shrink: 0; white-space: nowrap; }
  .chip-add, .chip-remove { min-width: 32px; min-height: 32px; }
  .chip-input { flex-shrink: 0; min-height: 32px; }
  .head-menu-trigger { width: 44px; height: 44px; right: 4px; bottom: 8px; }
}
.head-menu {
  position: absolute;
  bottom: 38px;
  right: 16px;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.1);
  padding: 4px 0;
  z-index: 10;
  min-width: 140px;
}
.head-menu button {
  display: block;
  width: 100%;
  text-align: left;
  background: transparent;
  border: none;
  padding: 6px 14px;
  font-size: 12px;
  color: var(--admin-fg);
  cursor: pointer;
  font-family: ui-sans-serif;
}
.head-menu button:hover:not(:disabled) { background: var(--admin-accent-soft); }
.head-menu .danger { color: var(--admin-danger-text); border-top: 1px solid var(--admin-border); }
</style>
