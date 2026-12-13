<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import { resolveLicense } from '@/editor/resolveLicense'
import { useEditorState } from '@/composables/useEditorState'

const props = defineProps<{
  mode: 'publish' | 'schedule'
  title: string
  space: string
  category: string
  slug: string
  visibility: string
  license: string | null
  cover: string | null
  publishAt: string | null
  tags: string[]
  summary: string
  wordCount: number
}>()

const emit = defineEmits<{ confirm: []; cancel: [] }>()
const { t, d } = useI18n()
const { allSpaces, siteConfig } = useEditorState()

const resolved = computed(() => {
  const space = allSpaces.value.find(s => s.slug === props.space)
  return resolveLicense(props.license, space, siteConfig.value)
})

// Soft warnings — non-blocking. User can publish anyway; these surface
// likely-unintentional gaps so they're not silently shipped.
const LOW_WORD_COUNT_THRESHOLD = 50

const warnings = computed<string[]>(() => {
  const list: string[] = []
  if (!props.cover) list.push(t('editor.publishModal.warnings.noCover'))
  if (props.tags.length === 0) list.push(t('editor.publishModal.warnings.noTags'))
  if (!props.summary.trim()) list.push(t('editor.publishModal.warnings.noSummary'))
  if (props.wordCount > 0 && props.wordCount < LOW_WORD_COUNT_THRESHOLD) {
    list.push(t('editor.publishModal.warnings.lowWordCount', { n: LOW_WORD_COUNT_THRESHOLD }))
  }
  return list
})

const fullUrl = computed(() =>
  `/${[props.space, props.category, props.slug].filter(Boolean).join('/')}`,
)

// The engine reads any value other than public or unlisted as private.
const isPrivate = computed(() => props.visibility !== 'public' && props.visibility !== 'unlisted')

const visibilityLabel = computed(() => {
  if (isPrivate.value) return t('editor.publishModal.visibilityPrivate')
  return props.visibility === 'unlisted'
    ? t('editor.publishModal.visibilityUnlisted')
    : t('editor.publishModal.visibilityPublic')
})

const formattedSchedule = computed(() => {
  if (!props.publishAt) return ''
  try {
    return d(new Date(props.publishAt), { dateStyle: 'long', timeStyle: 'short' })
  } catch {
    return props.publishAt
  }
})

const noteText = computed(() => {
  if (props.mode === 'schedule') return t('editor.publishModal.noteSchedule', { at: formattedSchedule.value })
  return isPrivate.value ? t('editor.publishModal.notePublishPrivate') : t('editor.publishModal.notePublish')
})

const modalTitle = computed(() =>
  props.mode === 'schedule'
    ? t('editor.publishModal.titleSchedule')
    : t('editor.publishModal.titlePublish'),
)

const confirmLabel = computed(() =>
  props.mode === 'schedule' ? t('editor.tabStrip.schedule') : t('editor.tabStrip.publishNow'),
)
</script>

<template>
  <BaseModal :title="modalTitle" @close="emit('cancel')">
    <div class="review">
      <div class="row">
        <span class="row-label">{{ t('editor.publishModal.titleField') }}</span>
        <span class="row-value row-value-strong">{{ title || t('editor.head.untitled') }}</span>
      </div>

      <div class="row">
        <span class="row-label">{{ t('editor.publishModal.url') }}</span>
        <code class="row-value row-value-url">{{ fullUrl }}</code>
      </div>

      <div class="row-pair">
        <div class="row">
          <span class="row-label">{{ t('editor.publishModal.visibility') }}</span>
          <span class="row-value">{{ visibilityLabel }}</span>
        </div>
        <div class="row">
          <span class="row-label">{{ t('editor.publishModal.license') }}</span>
          <span class="row-value">
            {{ resolved.fromDefault ? t('editor.publishModal.licenseDefault', { value: resolved.name }) : resolved.name }}
          </span>
        </div>
      </div>

      <div class="row">
        <span class="row-label">{{ t('editor.publishModal.cover') }}</span>
        <span v-if="cover" class="row-value">{{ cover }}</span>
        <span v-else class="row-value row-value-muted">{{ t('editor.publishModal.coverNone') }}</span>
      </div>

      <div v-if="mode === 'schedule'" class="row">
        <span class="row-label">{{ t('editor.publishModal.scheduleAt') }}</span>
        <span class="row-value row-value-strong">{{ formattedSchedule }}</span>
      </div>
    </div>

    <div v-if="warnings.length > 0" class="warnings" data-testid="publish-modal-warnings">
      <div class="warnings-heading">
        <span class="warnings-icon i-carbon-warning"></span>
        {{ t('editor.publishModal.warnings.heading') }}
      </div>
      <ul class="warnings-list">
        <li v-for="(w, idx) in warnings" :key="idx">{{ w }}</li>
      </ul>
    </div>

    <div class="note">
      <span class="note-icon i-carbon-information"></span>
      <span class="note-text">{{ noteText }}</span>
    </div>

    <template #footer>
      <button
        data-testid="publish-modal-cancel"
        class="btn-secondary"
        @click="emit('cancel')"
      >{{ t('common.cancel') }}</button>
      <button
        data-testid="publish-modal-confirm"
        class="btn-primary"
        @click="emit('confirm')"
      >{{ confirmLabel }}</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.review {
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 18px 22px 20px;
}
.row { display: flex; flex-direction: column; gap: 5px; min-width: 0; }
.row-pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 18px 24px;
}
.row-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  color: var(--admin-muted);
}
.row-value {
  font-size: 14px;
  color: var(--admin-fg);
  line-height: 1.4;
  word-break: break-word;
}
.row-value-strong { font-weight: 500; }
.row-value-muted { color: var(--admin-muted); font-style: italic; }
.row-value-url {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12.5px;
  background: var(--admin-accent-soft);
  padding: 7px 11px;
  border-radius: 4px;
  color: var(--admin-accent-text);
  align-self: flex-start;
  max-width: 100%;
  overflow-x: auto;
}
.warnings {
  margin: 0 22px;
  padding: 12px 14px;
  background: color-mix(in srgb, var(--admin-warning) 14%, var(--admin-surface));
  border: 1px solid color-mix(in srgb, var(--admin-warning) 40%, var(--admin-surface));
  border-radius: 5px;
}
.warnings-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  color: var(--admin-warning-text);
  margin-bottom: 8px;
}
.warnings-icon { font-size: 14px; color: var(--admin-warning-text); }
.warnings-list {
  margin: 0;
  padding: 0 0 0 18px;
  font-size: 13px;
  color: var(--admin-fg);
  line-height: 1.5;
}
.warnings-list li { margin-bottom: 4px; }
.warnings-list li:last-child { margin-bottom: 0; }
.note {
  display: flex;
  gap: 10px;
  align-items: flex-start;
  font-size: 13px;
  color: var(--admin-fg);
  border-top: 1px solid var(--admin-border);
  padding: 16px 22px 6px;
  margin: 14px 0 0;
}
.note-icon {
  font-size: 16px;
  color: var(--admin-warning-text);
  flex-shrink: 0;
  margin-top: 1px;
}
.note-text { line-height: 1.5; }
</style>
