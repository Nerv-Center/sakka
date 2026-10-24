<script lang="ts">
/** How long the gallery follows a new theme's rebuild before it reports that
 *  the build didn't finish. A site build takes seconds to a minute. */
export const BUILD_WAIT_MS = 120_000
</script>

<script setup lang="ts">
import { ref, computed } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  listThemes, createTheme, deleteTheme, importTheme, exportTheme,
  getThemeAssignments, listAdminSpaces, waitForBuild, getSettings,
} from '@/api/client'
import type { ThemeInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import ThemeThumbnail from '@/components/theme/ThemeThumbnail.vue'
import AssignThemeModal from '@/components/theme/AssignThemeModal.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const themeList = ref<ThemeInfo[]>([])
const assignments = ref<[string, string][]>([])
const spaceSlugs = ref<string[]>([])

const showNewTheme = ref(false)
const newThemeName = ref('')
const newThemeFrom = ref('')
const creatingTheme = ref(false)
const deletingTheme = ref('')
const search = ref('')
const assigningTheme = ref<string | null>(null)
const importing = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [thms, assigns, spaces, settings] = await Promise.all([
    listThemes(), getThemeAssignments(), listAdminSpaces(), getSettings(),
  ])
  themeList.value = thms
  assignments.value = assigns
  homepageTheme.value = settings.config.homepage_theme
  siteDefault.value = settings.config.default_theme ?? 'vanilla-base'
  spaceSlugs.value = spaces.map(space => space.slug)
}, error)

async function reloadAssignments() {
  assignments.value = await getThemeAssignments()
}

// The site default and homepage themes (Settings, Appearance), as the server
// resolves them. Neither is an assignment.
const homepageTheme = ref('')
const siteDefault = ref('vanilla-base')

function themeChips(slug: string): string[] {
  const chips: string[] = []
  if (homepageTheme.value === slug) chips.push('Homepage')
  for (const [scope, theme] of assignments.value) {
    if (theme === slug && scope.startsWith('space.')) chips.push(scope.slice(6))
  }
  return chips
}

// A space without its own assignment renders with the site default theme.
const spacesOnDefault = computed(() => {
  const assigned = new Set(assignments.value.filter(([scope]) => scope.startsWith('space.')).map(([scope]) => scope.slice(6)))
  return spaceSlugs.value.filter(slug => !assigned.has(slug)).length
})

function themeUsage(slug: string) {
  const chips = themeChips(slug)
  const isDefault = slug === siteDefault.value
  const isHomepage = chips.includes('Homepage')
  const usedBy = chips.filter(c => c !== 'Homepage')
  const byDefault = isDefault ? spacesOnDefault.value : 0
  return { inUse: isDefault || chips.length > 0, isDefault, isHomepage, usedBy, byDefault, spaceCount: usedBy.length + byDefault }
}

function spacesLabel(slug: string): string {
  const { isHomepage, usedBy, byDefault, spaceCount } = themeUsage(slug)
  if (byDefault > 0) {
    return usedBy.length > 0
      ? t('pages.themesPage.spacesPartlyByDefault', { total: spaceCount, n: byDefault })
      : t('pages.themesPage.spacesByDefault', { n: byDefault })
  }
  if (usedBy.length > 0) return usedBy.join(', ')
  return isHomepage ? t('pages.themesPage.homepageTheme') : t('pages.themesPage.noSpaces')
}

const filteredThemes = computed(() => {
  const q = search.value.toLowerCase().trim()
  if (!q) return themeList.value
  return themeList.value.filter(x => x.slug.toLowerCase().includes(q))
})

// Themes whose rebuild is still running; their cards don't open meanwhile.
const building = ref(new Set<string>())

/** Add a created or imported theme to the list and follow the site rebuild
 *  that publishes its stylesheet, without holding up the dialog. */
function addTheme(theme: ThemeInfo) {
  themeList.value.push(theme)
  themeList.value.sort((a, b) => a.slug.localeCompare(b.slug))
  if (theme.build_id) void followBuild(theme.slug, theme.build_id)
}

async function followBuild(slug: string, buildId: string) {
  building.value = new Set(building.value).add(slug)
  let timer: ReturnType<typeof setTimeout> | undefined
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(t('pages.themesPage.buildTimedOut', { slug }))), BUILD_WAIT_MS)
  })
  try {
    await Promise.race([waitForBuild(buildId), timeout])
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Build failed. Check the server logs.')
  } finally {
    clearTimeout(timer)
    const rest = new Set(building.value)
    rest.delete(slug)
    building.value = rest
  }
}

async function handleCreateTheme() {
  if (!newThemeName.value.trim()) return
  creatingTheme.value = true
  error.value = ''
  try {
    const theme = await createTheme({
      name: newThemeName.value.trim(),
      from: newThemeFrom.value || undefined,
      // A theme based on another starts out looking like it, edits included.
      copy_settings: true,
    })
    newThemeName.value = ''
    newThemeFrom.value = ''
    showNewTheme.value = false
    addTheme(theme)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create theme')
  } finally {
    creatingTheme.value = false
  }
}

async function handleDeleteTheme(slug: string) {
  if (!confirm(`Delete theme "${slug}"? This cannot be undone.`)) return
  deletingTheme.value = slug
  error.value = ''
  try {
    await deleteTheme(slug)
    themeList.value = themeList.value.filter(x => x.slug !== slug)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete theme')
  } finally {
    deletingTheme.value = ''
  }
}

async function handleDuplicateTheme(slug: string) {
  const name = prompt('Name for the duplicate:', `${slug}-copy`)
  if (!name?.trim()) return
  creatingTheme.value = true
  error.value = ''
  try {
    const theme = await createTheme({ name: name.trim(), from: slug, copy_settings: true })
    addTheme(theme)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to duplicate theme')
  } finally {
    creatingTheme.value = false
  }
}

async function handleImportFile(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  importing.value = true
  error.value = ''
  try {
    addTheme(await importTheme(file))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to import theme')
  } finally {
    importing.value = false
    // Reset so re-picking the same file fires `change` again.
    input.value = ''
  }
}

async function handleExportTheme(slug: string) {
  error.value = ''
  try {
    await exportTheme(slug)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to export theme')
  }
}

const themeFromOptions = computed(() => [
  { name: 'vanilla-base', slug: '' },
  ...themeList.value.filter(x => x.slug !== 'vanilla-base').map(x => ({ name: x.slug, slug: x.slug })),
])

</script>

<template>
  <PageHeader class="flex-wrap" :title="t('pages.themesPage.title')" :count="t('pages.themesPage.count', { n: themeList.length })">
    <template #actions>
      <div class="flex flex-wrap items-center gap-x-4 gap-y-2">
        <input
          ref="fileInput"
          type="file"
          accept=".zip"
          class="hidden"
          @change="handleImportFile"
        >
        <button
          class="btn-secondary flex items-center gap-1.5"
          :disabled="importing"
          @click="fileInput?.click()"
        >
          <div class="i-carbon-upload text-base"></div>
          {{ importing ? t('pages.themesPage.importing') : t('pages.themesPage.import') }}
        </button>
        <button
          class="btn-primary flex items-center gap-1.5"
          @click="showNewTheme = !showNewTheme"
        >
          <div class="i-carbon-add text-base"></div>
          {{ showNewTheme ? t('pages.themesPage.cancel') : t('pages.themesPage.newTheme') }}
        </button>
      </div>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.themesPage.loading')" />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Search -->
      <FilterBar
        v-if="themeList.length > 2"
        v-model:search="search"
        class="mb-4"
        search-class="w-full max-w-xs"
        expandable="never"
        :placeholder="t('pages.themesPage.searchPlaceholder')"
      />

      <!-- Theme grid -->
      <div v-if="filteredThemes.length > 0" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
        <div
          v-for="thm in filteredThemes"
          :key="thm.slug"
          class="theme-card"
          :class="themeUsage(thm.slug).isDefault ? 'theme-card-default' : ''"
        >
          <!-- The whole card opens the theme. The footer's link and buttons
               sit beside that link, not inside it, and above its hit area. -->
          <component
            :is="building.has(thm.slug) ? 'div' : RouterLink"
            :to="building.has(thm.slug) ? undefined : `/themes/${thm.slug}`"
            :aria-disabled="building.has(thm.slug) || undefined"
            class="theme-open no-underline"
          >
            <!-- Preview thumbnail -->
            <div class="theme-preview">
              <ThemeThumbnail :theme="thm.slug" :palette="thm.palette" />

              <!-- Badges -->
              <div class="theme-badges">
                <span v-if="building.has(thm.slug)" class="theme-badge badge-inuse">{{ t('pages.themesPage.building') }}</span>
                <span v-if="thm.slug === 'vanilla-base'" class="theme-badge badge-builtin">{{ t('pages.themesPage.badgeBuiltin') }}</span>
                <span v-for="chip in themeChips(thm.slug)" :key="chip" class="theme-badge" :class="chip === 'Homepage' ? 'badge-homepage' : 'badge-inuse'">{{ chip }}</span>
              </div>
            </div>

            <!-- Body -->
            <div class="theme-body">
              <div class="theme-name">{{ thm.slug }}</div>
              <div class="theme-meta">
                <span>{{ t('pages.themesPage.templateCount', { n: thm.templates.length }) }}</span>
                <template v-if="themeUsage(thm.slug).spaceCount > 0">
                  <span class="text-admin-muted">&middot;</span>
                  <span>{{ t('pages.themesPage.spaceCount', { n: themeUsage(thm.slug).spaceCount }) }}</span>
                </template>
              </div>
            </div>
          </component>

          <!-- Footer -->
          <div class="theme-footer">
            <div class="theme-usage">
              <RouterLink
                v-if="themeUsage(thm.slug).isDefault"
                to="/admin/settings/appearance"
                class="theme-site-default"
              >{{ t('pages.themesPage.siteDefault') }}</RouterLink>
              <span class="theme-spaces">
                {{ spacesLabel(thm.slug) }}
              </span>
            </div>
            <div class="theme-actions">
              <button
                class="action-btn"
                :title="t('pages.themesPage.assignToScopes')"
                @click="assigningTheme = thm.slug"
              >
                <div class="i-carbon-tag text-xs"></div>
              </button>
              <button
                class="action-btn"
                :title="t('pages.themesPage.duplicate')"
                @click="handleDuplicateTheme(thm.slug)"
              >
                <div class="i-carbon-copy text-xs"></div>
              </button>
              <button
                class="action-btn"
                :title="t('pages.themesPage.export')"
                @click="handleExportTheme(thm.slug)"
              >
                <div class="i-carbon-download text-xs"></div>
              </button>
              <button
                v-if="thm.slug !== 'vanilla-base' && !themeUsage(thm.slug).inUse"
                class="action-btn action-danger"
                :title="deletingTheme === thm.slug ? t('pages.themesPage.deleting') : t('pages.themesPage.delete')"
                :disabled="deletingTheme === thm.slug"
                @click="handleDeleteTheme(thm.slug)"
              >
                <div class="i-carbon-trash-can text-xs"></div>
              </button>
            </div>
          </div>
        </div>
      </div>

      <div v-else-if="search" class="text-center py-8 text-admin-muted text-sm">
        {{ t('pages.themesPage.noMatch', { search }) }}
      </div>

      <div v-else class="text-center py-12 text-admin-muted">
        <div class="text-3xl mb-2">{{ t('pages.themesPage.noThemesYet') }}</div>
        <p class="text-sm">{{ t('pages.themesPage.noThemesHint') }}</p>
      </div>
    </template>
  </div>

  <!-- Create theme modal -->
  <BaseModal
    v-if="showNewTheme"
    :title="t('pages.themesPage.createModal.title')"
    width="400"
    @close="showNewTheme = false"
  >
    <div class="px-5 py-4 space-y-3.5">
      <div class="create-row">
        <div class="create-field grow">
          <label>{{ t('pages.themesPage.createModal.labelName') }}</label>
          <input
            v-model="newThemeName"
            type="text"
            :placeholder="t('pages.themesPage.createModal.namePlaceholder')"
            class="input-base"
            @keydown.enter="handleCreateTheme"
          >
        </div>
        <div class="create-field" style="width:140px;">
          <label>{{ t('pages.themesPage.createModal.labelBasedOn') }}</label>
          <SearchSelect v-model="newThemeFrom" :options="themeFromOptions" placeholder="vanilla-base" />
        </div>
      </div>
    </div>
    <template #footer>
      <button class="btn-secondary" @click="showNewTheme = false">{{ t('pages.themesPage.createModal.cancel') }}</button>
      <button
        class="btn-primary"
        :disabled="!newThemeName.trim() || creatingTheme"
        @click="handleCreateTheme"
      >
        {{ creatingTheme ? t('pages.themesPage.createModal.creating') : t('pages.themesPage.createModal.create') }}
      </button>
    </template>
  </BaseModal>

  <!-- Assign theme modal -->
  <AssignThemeModal
    v-if="assigningTheme"
    :theme="assigningTheme"
    @close="assigningTheme = null"
    @changed="reloadAssignments"
  />
</template>

<style scoped>
/* ── Create modal form ────────────────────────────────────────── */
.create-row {
  display: flex;
  gap: 0.625rem;
  align-items: flex-end;
  margin-bottom: 0.75rem;
}
.create-field {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}
.create-field.grow { flex: 1; }
.create-field label {
  font-size: 0.65rem;
  color: var(--admin-muted);
  font-weight: 500;
}

/* ── Theme cards ─────────────────────────────────────────────── */
.theme-card {
  position: relative;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 0.625rem;
  overflow: hidden;
  transition: all 0.15s;
}
.theme-card:hover {
  border-color: var(--admin-accent);
  box-shadow: 0 2px 8px rgba(0,0,0,0.06);
}
.theme-open { display: block; }
/* The link's hit area covers the whole card; the footer's own link and
   buttons sit above it. */
.theme-open::after {
  content: '';
  position: absolute;
  inset: 0;
}
.theme-site-default,
.theme-actions {
  position: relative;
  z-index: 1;
}
.theme-card-default {
  border-color: var(--admin-accent);
  box-shadow: 0 0 0 1px var(--admin-accent-soft);
}

/* ── Preview thumbnail ───────────────────────────────────────── */
.theme-preview { position: relative; overflow: hidden; }

/* ── Badges ──────────────────────────────────────────────────── */
.theme-badges {
  position: absolute;
  top: 0.375rem;
  right: 0.375rem;
  display: flex;
  gap: 0.2rem;
}
.theme-badge {
  font-size: 0.58rem;
  font-weight: 600;
  padding: 0.1rem 0.4rem;
  border-radius: 99px;
}
.badge-builtin { background: var(--admin-bg); color: var(--admin-muted); }
.badge-homepage { background: #ecfdf5; color: #059669; }
.badge-inuse { background: #fef3c7; color: #d97706; }

/* ── Card body + footer ──────────────────────────────────────── */
.theme-body { padding: 0.625rem 0.875rem; }
.theme-name { font-size: 0.85rem; font-weight: 600; color: var(--admin-fg); }
.theme-meta {
  font-size: 0.68rem;
  color: var(--admin-muted);
  margin-top: 0.15rem;
  display: flex;
  align-items: center;
  gap: 0.375rem;
}

.theme-footer {
  padding: 0.5rem 0.875rem;
  border-top: 1px solid var(--admin-border);
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.theme-usage { display: flex; align-items: baseline; gap: 0.5rem; min-width: 0; }
.theme-site-default {
  font-size: 0.62rem;
  font-weight: 600;
  color: var(--admin-accent);
  text-decoration: none;
  white-space: nowrap;
}
.theme-site-default:hover { text-decoration: underline; }
.theme-spaces {
  font-size: 0.62rem;
  color: var(--admin-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 12rem;
}
.theme-actions { display: flex; gap: 0.125rem; }
.action-btn {
  width: 1.5rem;
  height: 1.5rem;
  border-radius: 0.25rem;
  border: none;
  background: transparent;
  cursor: pointer;
  color: var(--admin-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
}
.action-btn:hover { background: var(--admin-bg); color: var(--admin-fg); }
.action-danger:hover { background: #fef2f2; color: #dc2626; }
</style>
