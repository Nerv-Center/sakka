<script setup lang="ts">
/**
 * /settings/editor — the editor settings dialog graduates to a full page on
 * the shared SettingsShell (see mockups/settings-shell-ia.html state 2).
 * User scope, so the save doctrine is auto-save: every change persists via
 * useEditorPrefs()'s own debounced write, no SaveFooter / provideSettingsSave
 * here (contrast with SettingsPage.vue, the instance hub, which is
 * explicit-save).
 *
 * Sections swap locally (activeId), not via child routes — this page has no
 * URL-per-section the way /admin/settings/:id does; a single hand-declared
 * route (router/index.ts) covers the whole surface, matching how
 * EditorSettingsDialog.vue always switched tabs client-side.
 */
import { ref, computed, watch, nextTick, provide, readonly, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import SettingsShell, { type ShellSection } from '@/components/settings/SettingsShell.vue'
import type { SettingsSearchEntry } from '@/components/settings/SettingsSearch.vue'
import LayoutSection from '@/components/editor-settings/LayoutSection.vue'
import EditorSection from '@/components/editor-settings/EditorSection.vue'
import AccessibilitySection from '@/components/editor-settings/AccessibilitySection.vue'
import AppearanceSettings from '@/components/editor/AppearanceSettings.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { buildEditorIndex } from '@/settings/search-index'

const { t } = useI18n()
const router = useRouter()

type SectionId = 'layout' | 'editor' | 'appearance' | 'accessibility'

// Mount-time load: localStorage first, then API-authoritative override —
// same call every settings surface that consumes useEditorPrefs makes from
// its own onMounted (see EditorSettingsDialog.vue).
const { load } = useEditorPrefs()
onMounted(() => { load() })

const sections = computed<ShellSection[]>(() => [
  { id: 'layout',        label: t('editor.editorSettingsDialog.catLayout'),        icon: 'i-carbon-template' },
  { id: 'editor',        label: t('editor.editorSettingsDialog.catEditor'),        icon: 'i-carbon-text-font' },
  { id: 'appearance',    label: t('editor.editorSettingsDialog.catAppearance'),    icon: 'i-carbon-color-palette' },
  { id: 'accessibility', label: t('editor.editorSettingsDialog.catAccessibility'), icon: 'i-carbon-accessibility' },
])
const activeId = ref<SectionId>('layout')
const activeSection = computed(() => sections.value.find(s => s.id === activeId.value))

// AppearanceSettings nests rail-style/editor-theme inside its collapsed
// Advanced disclosure (v-if content — the anchors are not in the DOM until
// it opens), so the jump handler needs its exposed expandAdvanced() to pop
// the disclosure before scrolling to either of them.
const appearanceRef = ref<{ expandAdvanced: () => void } | null>(null)

function onNavigate(id: string) { activeId.value = id as SectionId }

const searchIndex = computed(() => buildEditorIndex(t))

// SettingsShell's search box owns its own query input; it only emits `jump`
// on selection. To reproduce EditorSettingsDialog's as-you-type row
// filtering (so AppearanceSettings — and the sibling sections below — hide
// non-matching rows while the user is still typing, not just after they
// pick a result) this page mirrors the live query via SettingsShell's
// `query-change` forward and recomputes matches itself, the same shape
// SettingsSearch.vue matches on internally.
const searchQuery = ref('')
const searchResults = computed<SettingsSearchEntry[]>(() => {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return []
  return searchIndex.value.filter((entry) => {
    const haystack = [entry.label, entry.description ?? '', ...(entry.keywords ?? []), entry.sectionLabel ?? entry.sectionId]
      .join(' ')
      .toLowerCase()
    return haystack.includes(q)
  })
})
const isFiltering = computed(() => searchQuery.value.trim() !== '' && searchResults.value.length > 0)
const matchingIds = computed<Set<string>>(() => new Set(searchResults.value.map(r => r.id)))
const matchingSectionIds = computed<Set<string>>(() => new Set(searchResults.value.map(r => r.sectionId)))

function isSettingVisible(id: string): boolean {
  return !isFiltering.value || matchingIds.value.has(id)
}

// Same provider key/shape EditorSettingsDialog.vue provides and
// AppearanceSettings.vue already injects (with a permissive default when
// nothing provides it) — so it filters here with zero changes of its own.
provide('settingsSearchContext', {
  isFiltering: readonly(isFiltering),
  matchingIds: readonly(matchingIds),
  isSettingVisible,
})

// Auto-switch to a matching section when the active one has no matches —
// avoids staring at a blank pane while typing, mirroring the dialog's own
// watch([isFiltering, matchingCategories], ...).
watch([isFiltering, matchingSectionIds], () => {
  if (isFiltering.value && !matchingSectionIds.value.has(activeId.value)) {
    const first = sections.value.find(s => matchingSectionIds.value.has(s.id))
    if (first) activeId.value = first.id as SectionId
  }
})

function onQueryChange(q: string) { searchQuery.value = q }

/** Jump contract: identical to SettingsPage.vue's. Entries whose real
 *  control lives on another top-level page (editor-fab-visible -> /profile)
 *  carry `route` and navigate straight there. Everything else lives in this
 *  page's own DOM across the four sections, so the handler switches to the
 *  owning section and then scrolls/highlights the matching data-setting-id. */
async function onJump(entry: SettingsSearchEntry) {
  if (entry.route) {
    router.push(entry.route)
    return
  }
  activeId.value = entry.sectionId as SectionId
  await nextTick()
  requestAnimationFrame(async () => {
    let el = document.querySelector<HTMLElement>(`[data-setting-id="${CSS.escape(entry.id)}"]`)
    if (!el) {
      // Not in the DOM: the anchor sits inside AppearanceSettings' closed
      // Advanced disclosure. Open it and look again.
      appearanceRef.value?.expandAdvanced()
      await nextTick()
      el = document.querySelector<HTMLElement>(`[data-setting-id="${CSS.escape(entry.id)}"]`)
    }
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
        :sections="sections"
        :active-id="activeId"
        :scope-label="t('settings.scopeEditor')"
        :foot-label="t('settings.editorRailFoot')"
        :search-index="searchIndex"
        @navigate="onNavigate"
        @jump="onJump"
        @query-change="onQueryChange"
      >
        <div class="autosave-chip absolute right-[30px] top-[30px] flex items-center gap-1.5 text-[11.5px] text-admin-muted">
          <span class="w-1.5 h-1.5 rounded-full bg-admin-success"></span>
          {{ t('settings.editorAutosaveChip') }}
        </div>

        <template v-if="activeSection">
          <div class="eyebrow">{{ t('settings.editorEyebrow') }} · {{ activeSection.label }}</div>
          <h2 class="content-h2">{{ activeSection.label }}</h2>
          <p class="lede">{{ t(`settings.editorLedes.${activeSection.id}`) }}</p>
        </template>

        <LayoutSection v-if="activeId === 'layout'" />
        <EditorSection v-else-if="activeId === 'editor'" />
        <AppearanceSettings v-else-if="activeId === 'appearance'" ref="appearanceRef" />
        <AccessibilitySection v-else-if="activeId === 'accessibility'" />
      </SettingsShell>
    </div>
  </div>
</template>

<style scoped>
/* Content-header trio (eyebrow / H2 / lede) — identical rules to
   SettingsPage.vue's, matching the approved mockup's typography. Duplicated
   rather than shared: three CSS rules don't justify a new component, and
   the task's own instruction is to match SettingsPage's pattern directly. */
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
</style>
