<script setup lang="ts">
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { settingsSections } from './settings/sections'
import PageHeader from '@/components/ui/PageHeader.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'
import { lastRestartRequired } from '@/api/client'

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
      <div
        v-if="lastRestartRequired.length"
        class="restart-notice mb-4 px-3 py-2 rounded-md text-admin-warning text-sm flex items-center justify-between"
      >
        {{ t('settings.restartNotice', { keys: lastRestartRequired.join(', ') }) }}
        <button class="icon-btn" @click="lastRestartRequired = []">
          <span class="i-carbon-close" />
        </button>
      </div>
      <RouterView />
    </div>
  </div>

  <SaveFooter :dirty="isDirty" :saving="saving" :save-status="saveStatus" @save="save()" @discard="discard()" />
</template>

<style scoped>
/* UnoCSS's `/NN` opacity suffix is a no-op on admin-warning (a bare
   var(--admin-warning) string, not an alpha-decomposable value) — see
   Badge.vue's TOKEN_DRIVEN comment. color-mix() is the real translucent
   wash; text-admin-warning (no suffix) already renders at correct full
   opacity so it's left as a plain utility class. */
.restart-notice { background: color-mix(in srgb, var(--admin-warning) 10%, transparent); }
</style>
