<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import {
  listThemes, listSpaces,
  createTheme, deleteTheme, importTheme, exportTheme,
  getThemeAssignments, setThemeAssignment, deleteThemeAssignment,
} from '@/api/client'
import type { ThemeInfo, SpaceInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const router = useRouter()

const themeList = ref<ThemeInfo[]>([])
const assignments = ref<[string, string][]>([])
const spaces = ref<SpaceInfo[]>([])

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
  const [thms, assigns, sbs] = await Promise.all([
    listThemes(), getThemeAssignments(), listSpaces(),
  ])
  themeList.value = thms
  assignments.value = assigns
  spaces.value = sbs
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

function currentThemeFor(scope: string): string {
  const match = assignments.value.find(([s]) => s === scope)
  if (match) return match[1]
  // Falls back to default
  const def = assignments.value.find(([s]) => s === 'default')
  return def ? def[1] : 'vanilla-base'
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

async function toggleAssignment(scope: string, slug: string, assigned: boolean) {
  error.value = ''
  try {
    if (assigned) {
      await deleteThemeAssignment(scope)
    } else {
      await setThemeAssignment(scope, slug)
    }
    await reloadAssignments()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update assignment')
  }
}

const filteredThemes = computed(() => {
  const q = search.value.toLowerCase().trim()
  if (!q) return themeList.value
  return themeList.value.filter(t => t.slug.toLowerCase().includes(q))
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
    themeList.value = themeList.value.filter(t => t.slug !== slug)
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
  ...themeList.value.filter(t => t.slug !== 'vanilla-base').map(t => ({ name: t.slug, slug: t.slug })),
])

function isDarkTheme(slug: string): boolean {
  return slug.includes('dark') || slug.includes('night') || slug.includes('midnight')
}
</script>

<template>
  <PageHeader title="Themes" :count="`${themeList.length} themes`">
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
        {{ importing ? 'Importing...' : 'Import' }}
      </button>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewTheme = !showNewTheme"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewTheme ? 'Cancel' : 'New Theme' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading themes..." />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Search -->
      <div v-if="themeList.length > 2" class="mb-4 max-w-xs">
        <input
          v-model="search"
          type="text"
          placeholder="Search themes..."
          class="input-base"
        >
      </div>

      <!-- Theme grid -->
      <div v-if="filteredThemes.length > 0" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
        <router-link
          v-for="t in filteredThemes"
          :key="t.slug"
          :to="`/themes/${t.slug}`"
          class="no-underline"
        >
          <div
            class="theme-card"
            :class="themeUsage(t.slug).isDefault ? 'theme-card-default' : ''"
          >
            <!-- Preview thumbnail -->
            <div class="theme-preview" :class="isDarkTheme(t.slug) ? 'theme-preview-dark' : 'theme-preview-light'">
              <div class="mini-page" :class="isDarkTheme(t.slug) ? 'mini-dark' : 'mini-light'">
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
                <span v-if="t.slug === 'vanilla-base'" class="theme-badge badge-builtin">Built-in</span>
                <span v-for="chip in themeChips(t.slug)" :key="chip" class="theme-badge" :class="chip === 'Default' ? 'badge-default' : chip === 'Homepage' ? 'badge-homepage' : 'badge-inuse'">{{ chip }}</span>
              </div>
            </div>

            <!-- Body -->
            <div class="theme-body">
              <div class="theme-name">{{ t.slug }}</div>
              <div class="theme-meta">
                <span>{{ t.templates.length }} templates</span>
                <template v-if="themeUsage(t.slug).usedBy.length > 0">
                  <span class="text-gray-300">&middot;</span>
                  <span>{{ themeUsage(t.slug).usedBy.length }} {{ themeUsage(t.slug).usedBy.length === 1 ? 'space' : 'spaces' }}</span>
                </template>
              </div>
            </div>

            <!-- Footer -->
            <div class="theme-footer">
              <span class="theme-spaces">
                {{ themeUsage(t.slug).isHomepage ? 'Homepage theme' : themeUsage(t.slug).usedBy.length > 0 ? themeUsage(t.slug).usedBy.join(', ') : 'No spaces' }}
              </span>
              <div class="theme-actions" @click.prevent.stop>
                <button
                  v-if="!themeUsage(t.slug).isDefault"
                  class="action-btn"
                  title="Make Default"
                  @click="makeDefault(t.slug)"
                >
                  <div class="i-carbon-star text-xs"></div>
                </button>
                <button
                  class="action-btn"
                  title="Assign to scopes"
                  @click="assigningTheme = t.slug"
                >
                  <div class="i-carbon-tag text-xs"></div>
                </button>
                <button
                  class="action-btn"
                  title="Customizations (per-scope overrides)"
                  @click="router.push(`/admin/themes/${t.slug}/customizations`)"
                >
                  <div class="i-carbon-color-palette text-xs"></div>
                </button>
                <button
                  class="action-btn"
                  title="Duplicate"
                  @click="handleDuplicateTheme(t.slug)"
                >
                  <div class="i-carbon-copy text-xs"></div>
                </button>
                <button
                  class="action-btn"
                  title="Export"
                  @click.prevent.stop="handleExportTheme(t.slug)"
                >
                  <div class="i-carbon-download text-xs"></div>
                </button>
                <button
                  v-if="t.slug !== 'vanilla-base' && !themeUsage(t.slug).inUse"
                  class="action-btn action-danger"
                  :title="deletingTheme === t.slug ? 'Deleting...' : 'Delete'"
                  :disabled="deletingTheme === t.slug"
                  @click="handleDeleteTheme(t.slug)"
                >
                  <div class="i-carbon-trash-can text-xs"></div>
                </button>
              </div>
            </div>
          </div>
        </router-link>
      </div>

      <div v-else-if="search" class="text-center py-8 text-gray-400 text-sm">
        No themes matching "{{ search }}"
      </div>

      <div v-else class="text-center py-12 text-gray-400">
        <div class="text-3xl mb-2">No themes yet</div>
        <p class="text-sm">Create your first theme to get started.</p>
      </div>
    </template>
  </div>

  <!-- Create theme modal -->
  <BaseModal
    v-if="showNewTheme"
    title="Create new theme"
    :width="400"
    @close="showNewTheme = false"
  >
    <div class="px-5 py-4 space-y-3.5">
      <div class="create-row">
        <div class="create-field grow">
          <label>Name</label>
          <input
            v-model="newThemeName"
            type="text"
            placeholder="e.g. cyberpunk-home"
            class="input-base"
            @keydown.enter="handleCreateTheme"
          >
        </div>
        <div class="create-field" style="width:140px;">
          <label>Based on</label>
          <SearchSelect v-model="newThemeFrom" :options="themeFromOptions" placeholder="vanilla-base" />
        </div>
      </div>
    </div>
    <template #footer>
      <button class="btn-secondary" @click="showNewTheme = false">Cancel</button>
      <button
        class="btn-primary"
        :disabled="!newThemeName.trim() || creatingTheme"
        @click="handleCreateTheme"
      >
        {{ creatingTheme ? 'Creating...' : 'Create' }}
      </button>
    </template>
  </BaseModal>

  <!-- Assign theme modal -->
  <BaseModal
    v-if="assigningTheme"
    :title="`Assign: ${assigningTheme}`"
    :width="440"
    @close="assigningTheme = null"
  >
    <div class="px-5 py-4">
      <p class="text-xs text-gray-400 mb-3">Check scopes to use this theme. Unchecked scopes inherit the default theme.</p>

      <!-- Homepage row -->
      <div
        class="assign-row"
        :class="assignments.some(([s, t]) => s === 'homepage' && t === assigningTheme) ? 'assign-row-active' : ''"
        @click="toggleAssignment('homepage', assigningTheme!, assignments.some(([s, t]) => s === 'homepage' && t === assigningTheme))"
      >
        <input
          type="checkbox"
          :checked="assignments.some(([s, t]) => s === 'homepage' && t === assigningTheme)"
          class="pointer-events-none accent-indigo-500"
        >
        <div class="flex-1 min-w-0">
          <div class="text-sm font-medium">Homepage</div>
        </div>
        <span class="assign-current">{{ currentThemeFor('homepage') }}</span>
      </div>

      <!-- Separator -->
      <div class="text-[10px] text-gray-400 uppercase tracking-wider mt-3 mb-1.5 px-1">Spaces</div>

      <!-- Space rows -->
      <template v-for="sp in spaces" :key="sp.slug">
        <div
          class="assign-row"
          :class="assignments.some(([s, t]) => s === `space.${sp.slug}` && t === assigningTheme) ? 'assign-row-active' : ''"
          @click="toggleAssignment(`space.${sp.slug}`, assigningTheme!, assignments.some(([s, t]) => s === `space.${sp.slug}` && t === assigningTheme))"
        >
          <input
            type="checkbox"
            :checked="assignments.some(([s, t]) => s === `space.${sp.slug}` && t === assigningTheme)"
            class="pointer-events-none accent-indigo-500"
          >
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium">{{ sp.name || sp.slug }}</div>
            <div class="text-[10px] text-gray-400">{{ sp.space_type || 'blog' }}</div>
          </div>
          <span class="assign-current">{{ currentThemeFor(`space.${sp.slug}`) }}</span>
        </div>
      </template>

      <p v-if="spaces.length === 0" class="text-xs text-gray-400 py-3 text-center">No spaces yet.</p>
    </div>
    <template #footer>
      <button class="btn-secondary" @click="assigningTheme = null">Done</button>
    </template>
  </BaseModal>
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
  color: #6b7280;
  font-weight: 500;
}

/* ── Theme cards ─────────────────────────────────────────────── */
.theme-card {
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 0.625rem;
  overflow: hidden;
  transition: all 0.15s;
}
.theme-card:hover {
  border-color: #c7d2fe;
  box-shadow: 0 2px 8px rgba(0,0,0,0.06);
}
.theme-card-default {
  border-color: #a5b4fc;
  box-shadow: 0 0 0 1px #eef2ff;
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
.theme-preview-light { background: linear-gradient(135deg, #f8fafc, #f1f5f9); }
.theme-preview-dark { background: linear-gradient(135deg, #1e293b, #0f172a); }

.mini-page {
  width: 140px;
  border-radius: 4px;
  padding: 8px;
  box-shadow: 0 1px 4px rgba(0,0,0,0.1);
  transform: scale(0.95);
}
.mini-light { background: #fff; }
.mini-dark { background: #1a1a2e; }

.mini-nav { display: flex; align-items: center; gap: 4px; margin-bottom: 6px; }
.mini-nav-brand { height: 3px; width: 24px; border-radius: 2px; }
.mini-nav-link { height: 2px; width: 14px; border-radius: 1px; }
.mini-hero { height: 18px; border-radius: 3px; margin-bottom: 5px; }
.mini-cards { display: flex; gap: 3px; margin-bottom: 5px; }
.mini-card { flex: 1; height: 14px; border-radius: 2px; }
.mini-line { height: 2px; border-radius: 1px; margin-bottom: 3px; }

.mini-light .mini-nav-brand { background: #1e293b; }
.mini-light .mini-nav-link { background: #94a3b8; }
.mini-light .mini-hero { background: linear-gradient(135deg, #818cf8, #a78bfa); }
.mini-light .mini-card { background: #e2e8f0; }
.mini-light .mini-line { background: #e2e8f0; }

.mini-dark .mini-nav-brand { background: #e2e8f0; }
.mini-dark .mini-nav-link { background: #475569; }
.mini-dark .mini-hero { background: linear-gradient(135deg, #6366f1, #8b5cf6); }
.mini-dark .mini-card { background: #334155; }
.mini-dark .mini-line { background: #334155; }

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
.badge-builtin { background: #f1f5f9; color: #64748b; }
.badge-default { background: #eef2ff; color: #6366f1; }
.badge-homepage { background: #ecfdf5; color: #059669; }
.badge-inuse { background: #fef3c7; color: #d97706; }

/* ── Card body + footer ──────────────────────────────────────── */
.theme-body { padding: 0.625rem 0.875rem; }
.theme-name { font-size: 0.85rem; font-weight: 600; color: #111; }
.theme-meta {
  font-size: 0.68rem;
  color: #9ca3af;
  margin-top: 0.15rem;
  display: flex;
  align-items: center;
  gap: 0.375rem;
}

.theme-footer {
  padding: 0.5rem 0.875rem;
  border-top: 1px solid #f1f5f9;
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.theme-spaces {
  font-size: 0.62rem;
  color: #c5c5c5;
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
  color: #c5c5c5;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
}
.action-btn:hover { background: #f3f4f6; color: #374151; }
.action-danger:hover { background: #fef2f2; color: #dc2626; }

/* ── Assign modal rows ──────────────────────────────────────── */
.assign-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.5rem 0.625rem;
  border-radius: 0.375rem;
  cursor: pointer;
  transition: all 0.15s;
  border: 1px solid transparent;
}
.assign-row:hover { background: #f9fafb; }
.assign-row-active {
  background: #eef2ff;
  border-color: #c7d2fe;
}
.assign-current {
  font-size: 0.625rem;
  color: #9ca3af;
  font-family: ui-monospace, monospace;
  white-space: nowrap;
}
</style>
