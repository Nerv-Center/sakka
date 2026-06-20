<script setup lang="ts">
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { settingsSections } from './settings/sections'
import PageHeader from '@/components/ui/PageHeader.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'

const { t } = useI18n()
const route = useRoute()
const { isDirty, saving, saveStatus, save, discard } = provideSettingsSave()

function isActive(sectionId: string): boolean {
  return route.path.endsWith(`/${sectionId}`)
}
</script>

<template>
  <PageHeader :title="t('pages.settingsPage.title')" />

  <div class="flex-1 overflow-y-auto">
    <!-- Tabs -->
    <div class="px-8 border-b border-admin-border bg-admin-surface flex gap-0">
      <RouterLink
        v-for="section in settingsSections"
        :key="section.id"
        :to="`/admin/settings/${section.id}`"
        class="px-4 py-2.5 text-sm border-b-2 -mb-px transition-colors no-underline"
        :class="isActive(section.id)
          ? 'border-admin-accent text-admin-accent font-medium'
          : 'border-transparent text-admin-muted hover:text-admin-fg hover:border-admin-border'"
      >
        <div v-if="section.icon" :class="section.icon" class="inline-block mr-1.5 text-base align-text-bottom op-70" />
        {{ section.label }}
      </RouterLink>
    </div>

    <!-- Active section -->
    <div class="p-8" :class="isDirty ? 'pb-24' : ''">
      <RouterView />
    </div>
  </div>

  <SaveFooter :dirty="isDirty" :saving="saving" :save-status="saveStatus" @save="save()" @discard="discard()" />
</template>
