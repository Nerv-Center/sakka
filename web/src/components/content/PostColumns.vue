<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import AnchoredPanel from '@/components/ui/AnchoredPanel.vue'
import { POST_COLUMNS, type PostColumn } from './post-columns'
const props = defineProps<{ hideSpace?: boolean }>()
const model = defineModel<PostColumn[]>({ required: true })
const { t } = useI18n()
const labels = computed(() => ({ title: t('content.postTable.columnTitle'), location: t(props.hideSpace ? 'content.postTable.columnCategory' : 'content.postTable.columnLocation'), modified: t('content.postTable.columnModified'), date: t('content.postTable.columnPublished'), status: t('content.postTable.columnStatus'), tags: t('content.postTable.columnTags') }))
function toggle(key: PostColumn) {
  if (key === 'title') return
  model.value = model.value.includes(key) ? model.value.filter(k => k !== key) : [...model.value, key]
}
</script>
<template>
  <AnchoredPanel :label="t('content.postTable.columns')">
    <template #trigger><span class="i-carbon-column" aria-hidden="true" />{{ t('content.postTable.columns') }}</template>
    <label v-for="key in POST_COLUMNS" :key="key" class="panel-option">
      <input type="checkbox" :checked="model.includes(key)" :disabled="key === 'title'" @change="toggle(key)">{{ labels[key] }}
    </label>
  </AnchoredPanel>
</template>
