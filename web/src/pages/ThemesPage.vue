<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  listThemes, createTheme, deleteTheme, importTheme, exportTheme,
  getThemeAssignments, setThemeAssignment,
} from '@/api/client'
import type { ThemeInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import AssignThemeModal from '@/components/theme/AssignThemeModal.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const themeList = ref<ThemeInfo[]>([])
const assignments = ref<[string, string][]>([])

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
  const [thms, assigns] = await Promise.all([
    listThemes(), getThemeAssignments(),
  ])
  themeList.value = thms
  assignments.value = assigns
}, error)

async function reloadAssignments() {
  assignments.value = await getThemeAssignments()
}

function themeChips(slug: string): string[] {
  const chips: string[] = []
  for (const [scope, theme] of assignments.value) {
    if (theme !== slug) continue
    if (scope === 'default') chips.push('Default')
    else if (scope === 'homepage') chips.push('Homepage')
    else if (scope.startsWith('space.')) chips.push(scope.slice(6))
  }
  return chips
}

function themeUsage(slug: string) {
  const chips = themeChips(slug)
  const isDefault = chips.includes('Default')
  const isHomepage = chips.includes('Homepage')
  const usedBy = chips.filter(c => c !== 'Default' && c !== 'Homepage')
  return { inUse: chips.length > 0, isDefault, isHomepage, usedBy }
}

async function makeDefault(slug: string) {
  error.value = ''
  try {
    await setThemeAssignment('default', slug)
    await reloadAssignments()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to set default theme')
  }
}

const filteredThemes = computed(() => {
  const q = search.value.toLowerCase().trim()
  if (!q) return themeList.value
  return themeList.value.filter(x => x.slug.toLowerCase().includes(q))
})

async function handleCreateTheme() {
  if (!newThemeName.value.trim()) return
  creatingTheme.value = true
  error.value = ''
  try {
    const theme = await createTheme({
      name: newThemeName.value.trim(),
      from: newThemeFrom.value || undefined,
    })
    themeList.value.push(theme)
    themeList.value.sort((a, b) => a.slug.localeCompare(b.slug))
    newThemeName.value = ''
    newThemeFrom.value = ''
    showNewTheme.value = false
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
    const theme = await createTheme({ name: name.trim(), from: slug })
    themeList.value.push(theme)
    themeList.value.sort((a, b) => a.slug.localeCompare(b.slug))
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
    const theme = await importTheme(file)
    themeList.value.push(theme)
    themeList.value.sort((a, b) => a.slug.localeCompare(b.slug))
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

function isDarkTheme(slug: string): boolean {
  return slug.includes('dark') || slug.includes('night') || slug.includes('midnight')
}
</script>

<template>
  <PageHeader :title="t('pages.themesPage.title')" :count="t('pages.themesPage.count', { n: themeList.length })">
    <template #actions>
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
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.themesPage.loading')" />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Search -->
      <div v-if="themeList.length > 2" class="mb-4 max-w-xs">
        <input
          v-model="search"
          type="text"
          :placeholder="t('pages.themesPage.searchPlaceholder')"
          class="input-base"
        >
      </div>

      <!-- Theme grid -->
      <div v-if="filteredThemes.length > 0" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
        <router-link
          v-for="thm in filteredThemes"
          :key="thm.slug"
          :to="`/themes/${thm.slug}`"
          class="no-underline"
        >
          <div
            class="theme-card"
            :class="themeUsage(thm.slug).isDefault ? 'theme-card-default' : ''"
          >
            <!-- Preview thumbnail -->
            <div class="theme-preview" :class="isDarkTheme(thm.slug) ? 'theme-preview-dark' : 'theme-preview-light'">
              <div class="mini-page" :class="isDarkTheme(thm.slug) ? 'mini-dark' : 'mini-light'">
                <div class="mini-nav">
                  <div class="mini-nav-brand"></div>
                  <div class="mini-nav-link"></div>
                  <div class="mini-nav-link"></div>
                </div>
                <div class="mini-hero"></div>
                <div class="mini-cards">
                  <div class="mini-card"></div>
                  <div class="mini-card"></div>
                  <div class="mini-card"></div>
                </div>
                <div class="mini-line w-70%"></div>
                <div class="mini-line w-45%"></div>
              </div>

              <!-- Badges -->
              <div class="theme-badges">
                <span v-if="thm.slug === 'vanilla-base'" class="theme-badge badge-builtin">{{ t('pages.themesPage.badgeBuiltin') }}</span>
                <span v-for="chip in themeChips(thm.slug)" :key="chip" class="theme-badge" :class="chip === 'Default' ? 'badge-default' : chip === 'Homepage' ? 'badge-homepage' : 'badge-inuse'">{{ chip }}</span>
              </div>
            </div>

            <!-- Body -->
            <div class="theme-body">
              <div class="theme-name">{{ thm.slug }}</div>
              <div class="theme-meta">
                <span>{{ t('pages.themesPage.templateCount', { n: thm.templates.length }) }}</span>
                <template v-if="themeUsage(thm.slug).usedBy.length > 0">
                  <span class="text-admin-muted">&middot;</span>
                  <span>{{ t('pages.themesPage.spaceCount', { n: themeUsage(thm.slug).usedBy.length }) }}</span>
                </template>
              </div>
            </div>

            <!-- Footer -->
            <div class="theme-footer">
              <span class="theme-spaces">
                {{ themeUsage(thm.slug).isHomepage ? t('pages.themesPage.homepageTheme') : themeUsage(thm.slug).usedBy.length > 0 ? themeUsage(thm.slug).usedBy.join(', ') : t('pages.themesPage.noSpaces') }}
              </span>
              <div class="theme-actions" @click.prevent.stop>
                <button
                  v-if="!themeUsage(thm.slug).isDefault"
                  class="action-btn"
                  :title="t('pages.themesPage.makeDefault')"
                  @click="makeDefault(thm.slug)"
                >
                  <div class="i-carbon-star text-xs"></div>
                </button>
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
                  @click.prevent.stop="handleExportTheme(thm.slug)"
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
        </router-link>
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
.theme-card-default {
  border-color: var(--admin-accent);
  box-shadow: 0 0 0 1px var(--admin-accent-soft);
}

/* ── Preview thumbnail ───────────────────────────────────────── */
.theme-preview {
  height: 7.5rem;
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
.theme-preview-light { background: linear-gradient(135deg, #f8fafc, #f1f5f9); } /* theme-token-allow: theme light/dark preview mockup */
.theme-preview-dark { background: linear-gradient(135deg, #1e293b, #0f172a); } /* theme-token-allow: theme light/dark preview mockup */

.mini-page {
  width: 140px;
  border-radius: 4px;
  padding: 8px;
  box-shadow: 0 1px 4px rgba(0,0,0,0.1);
  transform: scale(0.95);
}
.mini-light { background: #fff; } /* theme-token-allow: theme light/dark preview mockup */
.mini-dark { background: #1a1a2e; } /* theme-token-allow: theme light/dark preview mockup */

.mini-nav { display: flex; align-items: center; gap: 4px; margin-bottom: 6px; }
.mini-nav-brand { height: 3px; width: 24px; border-radius: 2px; }
.mini-nav-link { height: 2px; width: 14px; border-radius: 1px; }
.mini-hero { height: 18px; border-radius: 3px; margin-bottom: 5px; }
.mini-cards { display: flex; gap: 3px; margin-bottom: 5px; }
.mini-card { flex: 1; height: 14px; border-radius: 2px; }
.mini-line { height: 2px; border-radius: 1px; margin-bottom: 3px; }

.mini-light .mini-nav-brand { background: #1e293b; } /* theme-token-allow: theme light/dark preview mockup */
.mini-light .mini-nav-link { background: #94a3b8; } /* theme-token-allow: theme light/dark preview mockup */
.mini-light .mini-hero { background: linear-gradient(135deg, #818cf8, #a78bfa); }
.mini-light .mini-card { background: #e2e8f0; } /* theme-token-allow: theme light/dark preview mockup */
.mini-light .mini-line { background: #e2e8f0; } /* theme-token-allow: theme light/dark preview mockup */

.mini-dark .mini-nav-brand { background: #e2e8f0; } /* theme-token-allow: theme light/dark preview mockup */
.mini-dark .mini-nav-link { background: #475569; } /* theme-token-allow: theme light/dark preview mockup */
.mini-dark .mini-hero { background: linear-gradient(135deg, #6366f1, #8b5cf6); } /* theme-token-allow: theme preview thumbnail — fixed indigo/violet decorative gradient */
.mini-dark .mini-card { background: #334155; } /* theme-token-allow: theme light/dark preview mockup */
.mini-dark .mini-line { background: #334155; } /* theme-token-allow: theme light/dark preview mockup */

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
.badge-default { background: var(--admin-accent-soft); color: var(--admin-accent); }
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
