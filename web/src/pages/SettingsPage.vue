<script setup lang="ts">
import { computed, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { settingsSections } from './settings/sections'
import SettingsShell, { type ShellSection } from '@/components/settings/SettingsShell.vue'
import type { SettingsSearchEntry } from '@/components/settings/SettingsSearch.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'
import { lastRestartRequired } from '@/api/client'
import { buildInstanceIndex } from '@/settings/search-index'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const { isDirty, saving, saveStatus, save, discard } = provideSettingsSave()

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

/** Jump contract: entries whose real control lives on another top-level page
 *  (firewall, profile) carry `route` and navigate straight there. Everything
 *  else lives in this shell's own DOM, so the handler switches to the
 *  owning section and then scrolls/highlights the matching
 *  data-setting-id — mirroring EditorSettingsDialog's own jump-and-flash
 *  behavior (web/src/components/editor/EditorSettingsDialog.vue), reusing
 *  the same global .setting-highlight class (web/src/base.css). Sections
 *  that don't exist yet (branding) simply have no matching child route —
 *  the push resolves to nothing further and the DOM query below finds no
 *  element, which is a silent no-op by design. */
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
    <div class="p-8">
      <SettingsShell
        :sections="shellSections"
        :active-id="activeId"
        :scope-label="t('settings.scopeInstance')"
        :foot-label="t('settings.railFoot', { n: shellSections.length })"
        :search-index="searchIndex"
        @navigate="onNavigate"
        @jump="onJump"
      >
        <template v-if="activeSection">
          <div class="eyebrow">{{ t('settings.scopeInstance') }} · {{ activeSection.label }}</div>
          <h2 class="content-h2">{{ activeSection.label }}</h2>
          <p class="lede">{{ t(`settings.ledes.${activeSection.id}`) }}</p>
        </template>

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
      </SettingsShell>
    </div>
  </div>

  <SaveFooter :dirty="isDirty" :saving="saving" :save-status="saveStatus" @save="save()" @discard="discard()" />
</template>

<style scoped>
/* Content-header trio (eyebrow / H2 / lede), matching the approved
   mockup's typography exactly (mockups/settings-shell-ia.html's
   .eyebrow / .shell-content > h2 / .lede). font-family: var(--admin-font-display)
   is the established idiom for editorial headings elsewhere in the admin
   (see ManuscriptHead.vue / NoteHead.vue / WikiPageHead.vue's .title rules)
   — a plain scoped rule rather than a UnoCSS utility, since there's no
   shortcut for an arbitrary custom-property font-family. */
.eyebrow {
  font-size: 10.5px;
  letter-spacing: 0.16em;
  text-transform: uppercase;
  color: var(--admin-muted);
  margin-bottom: 6px;
}
.content-h2 {
  font-family: var(--admin-font-display);
  font-weight: 600;
  font-size: 26px;
  line-height: 1.2;
  margin-bottom: 4px;
  color: var(--admin-fg);
}
.lede {
  color: var(--admin-muted);
  font-size: 13.5px;
  margin-bottom: 22px;
  max-width: 60ch;
}

/* UnoCSS's `/NN` opacity suffix is a no-op on admin-warning (a bare
   var(--admin-warning) string, not an alpha-decomposable value) — see
   Badge.vue's TOKEN_DRIVEN comment. color-mix() is the real translucent
   wash; text-admin-warning (no suffix) already renders at correct full
   opacity so it's left as a plain utility class. */
.restart-notice { background: color-mix(in srgb, var(--admin-warning) 10%, transparent); }
</style>
