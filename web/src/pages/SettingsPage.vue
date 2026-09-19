<script setup lang="ts">
import { computed, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { settingsSections } from './settings/sections'
import SettingsShell, { type ShellSection } from '@/components/settings/SettingsShell.vue'
import type { SettingsSearchEntry } from '@/components/settings/SettingsSearch.vue'
import { lastRestartRequired } from '@/api/client'
import { buildInstanceIndex } from '@/settings/search-index'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()

// Static — sections.ts is a module-level array, not a reactive source.
const shellSections: ShellSection[] = settingsSections.map(s => ({ id: s.id, label: s.label, icon: s.icon }))

// t() calls inside register locale dependencies, so this stays correct if
// the app ever gains a second locale.
const searchIndex = computed(() => buildInstanceIndex(t))

// Same match rule the old tab strip used (route.path.endsWith(`/${id}`)),
// carried over so a route like /admin/settings/general still resolves the
// same section regardless of how it was reached (direct link, redirect, tab).
const activeSection = computed(() => settingsSections.find(s => route.path.endsWith(`/${s.id}`)))
const activeId = computed(() => activeSection.value?.id ?? '')

function onNavigate(id: string) {
  router.push(`/admin/settings/${id}`)
}

/** Cross-route results navigate to their owner; local results highlight the row. */
async function onJump(entry: SettingsSearchEntry) {
  if (entry.route) {
    router.push(entry.route)
    return
  }
  await router.push(`/admin/settings/${entry.sectionId}`)
  await nextTick()
  requestAnimationFrame(() => {
    const el = document.querySelector<HTMLElement>(`[data-setting-id="${CSS.escape(entry.id)}"]`)
    if (!el) return
    el.scrollIntoView({ block: 'center', behavior: 'smooth' })
    el.classList.add('setting-highlight')
    setTimeout(() => el.classList.remove('setting-highlight'), 2000)
  })
}
</script>

<template>
  <div class="flex-1 overflow-y-auto">
    <div class="p-4 md:p-8">
      <SettingsShell
        :sections="shellSections"
        :active-id="activeId"
        :scope-label="t('settings.scopeInstance')"
        :search-index="searchIndex"
        @navigate="onNavigate"
        @jump="onJump"
      >
        <template v-if="activeSection">
          <h2 class="content-h2">{{ activeSection.label }}</h2>
        </template>

        <div
          v-if="lastRestartRequired.length"
          class="restart-notice mb-4 px-3 py-2 rounded-md text-admin-warning text-sm flex items-center justify-between"
        >
          {{ t('settings.restartNotice', { keys: lastRestartRequired.join(', ') }) }}
          <button class="icon-btn" :aria-label="t('common.close')" @click="lastRestartRequired = []">
            <span class="i-carbon-close" />
          </button>
        </div>

        <RouterView />
      </SettingsShell>
    </div>
  </div>

</template>

<style scoped>
.content-h2 {
  font-family: var(--admin-font-display);
  font-weight: 600;
  font-size: 26px;
  line-height: 1.2;
  margin-bottom: 22px;
  color: var(--admin-fg);
}

/* UnoCSS's `/NN` opacity suffix is a no-op on admin-warning (a bare
   var(--admin-warning) string, not an alpha-decomposable value) — see
   Badge.vue's TOKEN_DRIVEN comment. color-mix() is the real translucent
   wash; text-admin-warning (no suffix) already renders at correct full
   opacity so it's left as a plain utility class. */
.restart-notice { background: color-mix(in srgb, var(--admin-warning) 10%, transparent); }
</style>
