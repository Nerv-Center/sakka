<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'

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
}>()

const emit = defineEmits<{ confirm: []; cancel: [] }>()
const { t, d } = useI18n()

const fullUrl = computed(() =>
  `/${[props.space, props.category, props.slug].filter(Boolean).join('/')}`,
)

const visibilityLabel = computed(() =>
  props.visibility === 'unlisted' ? t('editor.publishModal.visibilityUnlisted') : t('editor.publishModal.visibilityPublic'),
)

const formattedSchedule = computed(() => {
  if (!props.publishAt) return ''
  try {
    return d(new Date(props.publishAt), 'long')
  } catch {
    return props.publishAt
  }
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
    <dl class="meta">
      <dt>{{ t('editor.publishModal.titleField') }}</dt>
      <dd>{{ title || t('editor.head.untitled') }}</dd>

      <dt>{{ t('editor.publishModal.url') }}</dt>
      <dd><code class="url">{{ fullUrl }}</code></dd>

      <dt>{{ t('editor.publishModal.visibility') }}</dt>
      <dd>{{ visibilityLabel }}</dd>

      <dt>{{ t('editor.publishModal.license') }}</dt>
      <dd v-if="license">{{ license }}</dd>
      <dd v-else class="muted">{{ t('editor.publishModal.licenseDefault') }}</dd>

      <dt>{{ t('editor.publishModal.cover') }}</dt>
      <dd v-if="cover">{{ cover }}</dd>
      <dd v-else class="muted">{{ t('editor.publishModal.coverNone') }}</dd>

      <template v-if="mode === 'schedule'">
        <dt>{{ t('editor.publishModal.scheduleAt') }}</dt>
        <dd>{{ formattedSchedule }}</dd>
      </template>
    </dl>

    <p class="note">
      {{ mode === 'schedule'
        ? t('editor.publishModal.noteSchedule', { at: formattedSchedule })
        : t('editor.publishModal.notePublish') }}
    </p>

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
.meta {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 6px 16px;
  margin: 0 0 14px;
  font-size: 13px;
}
.meta dt {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: #5b6d8c;
  letter-spacing: 0.1em;
  text-transform: uppercase;
  padding-top: 1px;
}
.meta dd {
  margin: 0;
  color: #1a1813;
}
.meta dd.muted { color: #8a8675; font-style: italic; }
.meta dd .url,
.meta dd > code.url {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12px;
  background: #f5f3ec;
  padding: 1px 6px;
  border-radius: 3px;
  color: #1e3d6f;
}
.note {
  font-size: 12px;
  color: #4d4a3c;
  font-style: italic;
  border-top: 1px solid #ece8db;
  padding-top: 12px;
  margin: 0;
}
</style>
