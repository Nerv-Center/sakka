<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import { settingsSections } from './settings/sections'
import { getInstanceSettings } from '@/api/client'
import { loadRestartPending, restartPending } from '@/settings/restart'
import { useSettingAnchor } from '@/settings/useSettingAnchor'

const { t, te } = useI18n()
const route = useRoute()
const root = ref<HTMLElement | null>(null)
useSettingAnchor(root)
// A list's editor lives under its section's path, so its heading stays the section's.
const activeSection = computed(() => settingsSections.find(s => route.path.endsWith(`/${s.id}`) || route.path.includes(`/${s.id}/`)))
const headerTitle = computed(() => t(activeSection.value?.labelKey ?? 'kanri.shell.nav.areas.settings'))

/** The settings waiting for a restart, named by their field labels. */
const restartLabels = computed(() => restartPending.value
  .map(key => te(`settings.fields.${key}.label`) ? t(`settings.fields.${key}.label`) : key)
  .join(', '))
// The section below shows its own error if the settings cannot be read.
onMounted(() => { loadRestartPending(getInstanceSettings).catch(() => {}) })
</script>

<template>
  <div class="flex flex-col flex-1 min-h-0">
    <PageHeader :title="headerTitle" />
    <div ref="root" class="flex-1 overflow-y-auto">
      <div class="p-4 md:p-8 max-w-5xl">
        <div v-if="restartPending.length" class="restart-notice mb-4 px-3 py-2 rounded-md text-admin-warning-text text-sm flex items-center justify-between">
          {{ t('settings.restartNotice', { keys: restartLabels }, restartPending.length) }}
          <button class="icon-btn" :aria-label="t('common.close')" @click="restartPending = []"><span class="i-carbon-close" /></button>
        </div>
        <RouterView />
      </div>
    </div>
  </div>
</template>

<style scoped>
/* UnoCSS's `/NN` opacity suffix is a no-op on admin-warning (a bare
   var(--admin-warning) string, not an alpha-decomposable value) — see
   Badge.vue's TOKEN_DRIVEN comment. color-mix() is the real translucent
   wash; text-admin-warning-text (no suffix) already renders at correct full
   opacity so it's left as a plain utility class. */
.restart-notice { background: color-mix(in srgb, var(--admin-warning) 10%, transparent); }
</style>
