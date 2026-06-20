<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { t } = useI18n()
const { summary } = useEditorState()
</script>

<template>
  <template v-if="props.zone === 'header'">
    <input
      v-model="summary"
      type="text"
      name="summary"
      :placeholder="t('editor.summaryBlock.addSummary')"
      class="w-full text-sm text-admin-muted italic border-none outline-none bg-transparent p-0 placeholder-admin-muted"
    >
  </template>
  <template v-else>
    <div class="p-3">
      <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.summaryBlock.label') }}</label>
      <textarea
        v-model="summary"
        rows="3"
        :placeholder="t('editor.summaryBlock.addSummary')"
        class="w-full text-sm text-admin-fg border border-admin-border rounded-md p-2 outline-none focus:border-admin-accent resize-y bg-admin-surface"
      ></textarea>
    </div>
  </template>
</template>
