<script setup lang="ts">
/** The signed-in user's own settings: profile and editor preferences in the shared settings shell. */
import { ref, computed, watch, nextTick, provide, readonly, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import SettingsShell, { type ShellSection } from '@/components/settings/SettingsShell.vue'
import type { SettingsSearchEntry } from '@/settings/search-entry'
import ProfileSection from '@/components/editor-settings/ProfileSection.vue'
import LayoutSection from '@/components/editor-settings/LayoutSection.vue'
import EditorSection from '@/components/editor-settings/EditorSection.vue'
import AccessibilitySection from '@/components/editor-settings/AccessibilitySection.vue'
import AppearanceSettings from '@/components/editor/AppearanceSettings.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { buildEditorIndex } from '@/settings/search-index'

const { t } = useI18n()
const router = useRouter()

type SectionId = 'profile' | 'layout' | 'editor' | 'appearance' | 'accessibility'

// /profile and /settings/editor both render this page and differ only in
// the section they open on.
const props = withDefaults(defineProps<{ initialSection?: SectionId }>(), { initialSection: 'layout' })

// Mount-time load: localStorage first, then API-authoritative override —
// same call every settings surface that consumes useEditorPrefs makes from
// its own onMounted (see EditorSettingsDialog.vue).
const { load } = useEditorPrefs()
onMounted(() => { load() })

const sections = computed<ShellSection[]>(() => [
  { id: 'profile',       label: t('editor.editorSettingsDialog.catProfile'),       icon: 'i-carbon-user' },
  { id: 'layout',        label: t('editor.editorSettingsDialog.catLayout'),        icon: 'i-carbon-template' },
  { id: 'editor',        label: t('editor.editorSettingsDialog.catEditor'),        icon: 'i-carbon-text-font' },
  { id: 'appearance',    label: t('editor.editorSettingsDialog.catAppearance'),    icon: 'i-carbon-color-palette' },
  { id: 'accessibility', label: t('editor.editorSettingsDialog.catAccessibility'), icon: 'i-carbon-accessibility' },
])
const activeId = ref<SectionId>(props.initialSection)
// A link from /profile to /settings/editor (or back) keeps this instance and
// changes only the prop, so follow it.
watch(() => props.initialSection, (id) => { activeId.value = id })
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

/** Jump contract: identical to SettingsPage.vue's. An entry whose control
 *  lives on another top-level page carries `route` and navigates straight
 *  there. Everything else lives in this page's own DOM across its sections,
 *  so the handler switches to the owning section and then scrolls to and
 *  highlights the matching data-setting-id. */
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
        :scope-label="t('settings.scopeUser')"
        :search-index="searchIndex"
        @navigate="onNavigate"
        @jump="onJump"
        @query-change="onQueryChange"
      >
        <template v-if="activeSection">
          <h2 class="content-h2">{{ activeSection.label }}</h2>
        </template>

        <ProfileSection v-if="activeId === 'profile'" />
        <LayoutSection v-else-if="activeId === 'layout'" />
        <EditorSection v-else-if="activeId === 'editor'" />
        <AppearanceSettings v-else-if="activeId === 'appearance'" ref="appearanceRef" />
        <AccessibilitySection v-else-if="activeId === 'accessibility'" />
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
</style>
