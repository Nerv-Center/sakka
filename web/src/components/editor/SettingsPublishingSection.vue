<script setup lang="ts">
import PublishingBlock from './PublishingBlock.vue'
import FormField from '@/components/ui/FormField.vue'
import { useEditorState } from '@/composables/useEditorState'
import { useI18n } from 'vue-i18n'

const { title, summary, limitedEditing } = useEditorState()
const { t } = useI18n()
</script>

<template>
  <section class="publishing-section">
    <div class="mobile-article-details">
      <FormField v-slot="{ id }" :label="t('editor.titleBlock.label')">
        <textarea :id="id" v-model="title" data-testid="settings-article-title" rows="3" />
      </FormField>
      <FormField v-slot="{ id }" :label="t('editor.summaryBlock.label')">
        <textarea :id="id" v-model="summary" :disabled="limitedEditing" data-testid="settings-article-summary" rows="5" />
      </FormField>
    </div>
    <PublishingBlock zone="panel" />
  </section>
</template>

<style scoped>
.publishing-section { padding: 4px 0; }
.mobile-article-details { display: none; }
@media (max-width: 699px) {
  .mobile-article-details { display: grid; gap: 16px; padding: 8px 12px 20px; }
  .mobile-article-details textarea {
    box-sizing: border-box; width: 100%; resize: vertical; padding: 10px;
    border: 1px solid var(--admin-border); border-radius: 4px;
    background: var(--admin-surface); color: var(--admin-fg);
    font: inherit; font-size: 16px; line-height: 1.5;
  }
  .mobile-article-details textarea:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
}
</style>
