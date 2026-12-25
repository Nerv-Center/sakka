<script lang="ts">
/** How long the gallery follows a new theme's rebuild before it reports that
 *  the build didn't finish. A site build takes seconds to a minute. */
export const BUILD_WAIT_MS = 120_000
</script>

<script setup lang="ts">
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import { ref, computed } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  listThemes, createTheme, importTheme, exportTheme,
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
import DeleteThemeDialog from '@/components/theme/DeleteThemeDialog.vue'
import DuplicateThemeDialog from '@/components/theme/DuplicateThemeDialog.vue'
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
const createError = ref('')
const filterBar = ref<InstanceType<typeof FilterBar> | null>(null)
const newThemeButton = ref<HTMLButtonElement | null>(null)
const deletingTheme = ref<string | null>(null)
const duplicatingTheme = ref<string | null>(null)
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

// Only the newest reload may change the page; an older one can answer later.
let newestReload = 0
let reloadError = ''
async function reloadAssignments() {
  const run = ++newestReload
  try {
    const loaded = await getThemeAssignments()
    if (run !== newestReload) return
    assignments.value = loaded
    if (error.value === reloadError) error.value = ''
  } catch (e: unknown) {
    if (run !== newestReload) return
    reloadError = toErrorMessage(e, 'Could not load this page. Reload the page to try again.')
    error.value = reloadError
  }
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

function openNewTheme() {
  createError.value = ''
  newThemeName.value = ''
  newThemeFrom.value = ''
  showNewTheme.value = true
}

async function handleCreateTheme() {
  if (!newThemeName.value.trim() || creatingTheme.value) return
  creatingTheme.value = true
  createError.value = ''
  try {
    const theme = await createTheme({
      name: newThemeName.value.trim(),
      from: newThemeFrom.value || undefined,
      // A theme based on another starts out looking like it, edits included.
      copy_settings: true,
    })
    showNewTheme.value = false
    addTheme(theme)
  } catch (e: unknown) {
    createError.value = toErrorMessage(e, 'Could not create theme. Try again.')
  } finally {
    creatingTheme.value = false
  }
}

function removeDeletedTheme(slug: string) {
  deletingTheme.value = null
  themeList.value = themeList.value.filter(x => x.slug !== slug)
}

/** Where the focus goes when a theme's card is gone. Two themes have no search field. */
function focusAfterDelete(): HTMLElement | null {
  return filterBar.value?.$el.querySelector('input') ?? newThemeButton.value
}

function showDuplicate(theme: ThemeInfo) {
  duplicatingTheme.value = null
  addTheme(theme)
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
    error.value = toErrorMessage(e, 'Could not import theme. Try again.')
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
    error.value = toErrorMessage(e, 'Could not export theme. Try again.')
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
          ref="newThemeButton"
          class="btn-primary flex items-center gap-1.5"
          @click="openNewTheme"
        >
          <div class="i-carbon-add text-base"></div>
          {{ t('pages.themesPage.newTheme') }}
        </button>
      </div>
    </template>
  </PageHeader>

  <div class="theme-gallery flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.themesPage.loading')" />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Search -->
      <FilterBar
        v-if="themeList.length > 2"
        ref="filterBar"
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
                <Badge v-if="building.has(thm.slug)" class="theme-badge" variant="warning" size="xs">{{ t('pages.themesPage.building') }}</Badge>
                <span v-if="thm.slug === 'vanilla-base'" class="theme-badge badge-builtin">{{ t('pages.themesPage.badgeBuiltin') }}</span>
                <Badge v-for="chip in themeChips(thm.slug)" :key="chip" class="theme-badge" :variant="chip === 'Homepage' ? 'success' : 'warning'" size="xs">{{ chip }}</Badge>
              </div>
            </div>

            <!-- Body -->
            <div class="theme-body">
              <div class="theme-name">{{ thm.slug }}</div>
              <div class="theme-meta">
                <span>{{ t('pages.themesPage.templateCount', { n: thm.templates.length }) }}<template v-if="themeUsage(thm.slug).spaceCount > 0">, {{ t('pages.themesPage.spaceCount', { n: themeUsage(thm.slug).spaceCount }) }}</template></span>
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
                @click="duplicatingTheme = thm.slug"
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
                :title="t('pages.themesPage.delete')"
                @click="deletingTheme = thm.slug"
              >
                <div class="i-carbon-trash-can text-xs"></div>
              </button>
            </div>
          </div>
        </div>
      </div>

      <EmptyState v-else-if="search" compact>{{ t('pages.themesPage.noMatch', { search }) }}</EmptyState>

      <EmptyState v-else icon="i-carbon-paint-brush">{{ t('pages.themesPage.noThemesYet') }}</EmptyState>
    </template>
  </div>

  <!-- Create theme modal -->
  <BaseModal
    v-if="showNewTheme"
    :title="t('pages.themesPage.createModal.title')"
    width="400px"
    :dismissible="!creatingTheme"
    initial-focus="input"
    @close="showNewTheme = false"
  >
    <div class="px-5 py-4 space-y-3.5">
      <ErrorBanner v-if="createError" role="alert" :message="createError" @dismiss="createError = ''" />
      <div class="create-row">
        <div class="create-field grow">
          <label for="new-theme-name">{{ t('pages.themesPage.createModal.labelName') }}</label>
          <input
            id="new-theme-name"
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
      <button class="btn-secondary" :disabled="creatingTheme" @click="showNewTheme = false">{{ t('pages.themesPage.createModal.cancel') }}</button>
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

  <DuplicateThemeDialog
    v-if="duplicatingTheme"
    :theme="duplicatingTheme"
    @created="showDuplicate"
    @close="duplicatingTheme = null"
  />

  <DeleteThemeDialog
    v-if="deletingTheme"
    :theme="deletingTheme"
    :fallback-focus="focusAfterDelete"
    @deleted="removeDeletedTheme(deletingTheme)"
    @close="deletingTheme = null"
  />
</template>

<style scoped>
.theme-gallery { container: theme-gallery / inline-size; }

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
.action-btn {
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
.badge-builtin {
  border-radius: 99px;
  font-size: 10px;
  font-weight: 500;
  padding: 2px 6px;
  background: var(--admin-bg);
  color: var(--admin-muted);
}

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
.action-danger:hover { background: color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface)); color: var(--admin-danger-text); }

/* Narrow panes and phones: buttons are 44 px, and a footer too narrow for
   both puts them below the text. */
@container theme-gallery (max-width: 42rem) {
  .theme-footer { flex-wrap: wrap; gap: 0.25rem 0.5rem; }
  .theme-actions { margin-left: auto; }
  .action-btn { width: 44px; height: 44px; }
}
</style>
