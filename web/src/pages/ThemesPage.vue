<script setup lang="ts">
import { ref, computed } from 'vue'
import {
  getSettings, listThemes, listSpaces,
  createTheme, deleteTheme,
} from '@/api/client'
import type { ThemeInfo, SpaceInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SearchSelect from '@/components/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const themeList = ref<ThemeInfo[]>([])
const defaultTheme = ref('')
const homepageTheme = ref('')
const spaces = ref<SpaceInfo[]>([])

const showNewTheme = ref(false)
const newThemeName = ref('')
const newThemeFrom = ref('')
const newThemeType = ref<'homepage' | 'content' | 'full'>('full')
const creatingTheme = ref(false)
const deletingTheme = ref('')
const search = ref('')

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, thms, sbs] = await Promise.all([
    getSettings(), listThemes(), listSpaces(),
  ])
  defaultTheme.value = settings.config.default_theme ?? ''
  homepageTheme.value = settings.runtime_settings['site.homepage_theme'] ?? ''
  themeList.value = thms
  spaces.value = sbs
}, error)

function themeUsage(slug: string) {
  const siteTheme = defaultTheme.value || 'default'
  const isSiteDefault = siteTheme === slug
  const isHomepage = homepageTheme.value === slug
  const usedBy = spaces.value.filter(s => s.theme === slug).map(s => s.name || s.slug)
  return { inUse: isSiteDefault || isHomepage || usedBy.length > 0, isSiteDefault, isHomepage, usedBy }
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
      theme_type: newThemeType.value,
    })
    themeList.value.push(theme)
    themeList.value.sort((a, b) => a.slug.localeCompare(b.slug))
    newThemeName.value = ''
    newThemeFrom.value = ''
    newThemeType.value = 'full'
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

const themeFromOptions = computed(() => [
  { name: 'default', slug: '' },
  ...themeList.value.filter(t => t.slug !== 'default').map(t => ({ name: t.slug, slug: t.slug })),
])

function isDarkTheme(slug: string): boolean {
  return slug.includes('dark') || slug.includes('night') || slug.includes('midnight')
}
</script>

<template>
  <PageHeader title="Themes" :count="`${themeList.length} themes`">
    <template #actions>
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

      <!-- New theme form with type selection -->
      <div v-if="showNewTheme" class="create-form">
        <div class="create-title">Create new theme</div>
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
            <SearchSelect v-model="newThemeFrom" :options="themeFromOptions" placeholder="default" />
          </div>
        </div>
        <label class="type-label">Type</label>
        <div class="type-cards">
          <div
            class="type-card"
            :class="newThemeType === 'homepage' && 'type-card-selected'"
            @click="newThemeType = 'homepage'"
          >
            <div class="type-card-icon">
              <div class="i-carbon-home text-lg"></div>
            </div>
            <div class="type-card-name">Homepage</div>
            <div class="type-card-desc">Landing page only</div>
          </div>
          <div
            class="type-card"
            :class="newThemeType === 'content' && 'type-card-selected'"
            @click="newThemeType = 'content'"
          >
            <div class="type-card-icon">
              <div class="i-carbon-document text-lg"></div>
            </div>
            <div class="type-card-name">Content</div>
            <div class="type-card-desc">Posts, wikis, spaces</div>
          </div>
          <div
            class="type-card"
            :class="newThemeType === 'full' && 'type-card-selected'"
            @click="newThemeType = 'full'"
          >
            <div class="type-card-icon">
              <div class="i-carbon-cube text-lg"></div>
            </div>
            <div class="type-card-name">Full</div>
            <div class="type-card-desc">Everything</div>
          </div>
        </div>
        <button
          class="btn-primary"
          :disabled="!newThemeName.trim() || creatingTheme"
          @click="handleCreateTheme"
        >
          {{ creatingTheme ? 'Creating...' : 'Create' }}
        </button>
      </div>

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
            :class="themeUsage(t.slug).isSiteDefault ? 'theme-card-default' : ''"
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
                <span v-if="t.slug === 'default'" class="theme-badge badge-builtin">Built-in</span>
                <span v-if="themeUsage(t.slug).isSiteDefault" class="theme-badge badge-default">Site Default</span>
                <span v-if="themeUsage(t.slug).isHomepage" class="theme-badge badge-homepage">Homepage</span>
                <span v-if="!themeUsage(t.slug).isSiteDefault && !themeUsage(t.slug).isHomepage && themeUsage(t.slug).usedBy.length > 0" class="theme-badge badge-inuse">In Use</span>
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
                  class="action-btn"
                  title="Duplicate"
                  @click="handleDuplicateTheme(t.slug)"
                >
                  <div class="i-carbon-copy text-xs"></div>
                </button>
                <button
                  v-if="t.slug !== 'default' && !themeUsage(t.slug).inUse"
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
</template>

<style scoped>
/* ── Create form ─────────────────────────────────────────────── */
.create-form {
  max-width: 560px;
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 0.625rem;
  padding: 1rem 1.125rem;
  margin-bottom: 1.25rem;
}
.create-title {
  font-size: 0.85rem;
  font-weight: 600;
  color: #111;
  margin-bottom: 0.75rem;
}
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

/* ── Type cards ──────────────────────────────────────────────── */
.type-label {
  font-size: 0.65rem;
  color: #6b7280;
  font-weight: 500;
  margin-bottom: 0.35rem;
  display: block;
}
.type-cards {
  display: flex;
  gap: 0.375rem;
  margin-bottom: 0.75rem;
}
.type-card {
  flex: 1;
  border: 2px solid #e5e7eb;
  border-radius: 0.5rem;
  padding: 0.6rem 0.5rem;
  cursor: pointer;
  text-align: center;
  transition: all 0.15s;
}
.type-card:hover { border-color: #a5b4fc; }
.type-card-selected { border-color: #6366f1; background: #eef2ff; }
.type-card-icon { color: #9ca3af; margin-bottom: 0.15rem; }
.type-card-selected .type-card-icon { color: #6366f1; }
.type-card-name { font-size: 0.72rem; font-weight: 600; color: #111; }
.type-card-desc { font-size: 0.58rem; color: #6b7280; margin-top: 0.1rem; }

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
</style>
