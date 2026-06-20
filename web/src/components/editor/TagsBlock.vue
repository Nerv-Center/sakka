<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { t } = useI18n()
const { tags, allTags } = useEditorState()
</script>

<template>
  <div :class="props.zone === 'panel' ? 'p-3' : ''">
    <label v-if="props.zone === 'panel'" class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.tagsBlock.label') }}</label>
    <SearchSelect
      v-model="tags"
      :options="allTags"
      label-key="name"
      value-key="name"
      secondary-key="count"
      multiple
      creatable
      :placeholder="t('editor.tagsBlock.addTag')"
    />
  </div>
</template>
