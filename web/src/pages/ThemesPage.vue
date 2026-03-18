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
const spaces = ref<SpaceInfo[]>([])

const showNewTheme = ref(false)
const newThemeName = ref('')
const newThemeFrom = ref('')
const creatingTheme = ref(false)
const deletingTheme = ref('')
const search = ref('')

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, thms, sbs] = await Promise.all([
    getSettings(), listThemes(), listSpaces(),
  ])
  defaultTheme.value = settings.config.default_theme ?? ''
  themeList.value = thms
  spaces.value = sbs
}, error)

function themeUsage(slug: string) {
  const siteTheme = defaultTheme.value || 'default'
  const isSiteDefault = siteTheme === slug
  const usedBy = spaces.value.filter(s => s.theme === slug).map(s => s.name || s.slug)
  return { inUse: isSiteDefault || usedBy.length > 0, isSiteDefault, usedBy }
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

const themeFromOptions = computed(() => [
  { name: 'default', slug: '' },
  ...themeList.value.filter(t => t.slug !== 'default').map(t => ({ name: t.slug, slug: t.slug })),
])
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

      <!-- New theme form -->
      <div v-if="showNewTheme" class="mb-6 p-4 bg-white rounded-lg border border-gray-200 max-w-xl">
        <div class="text-sm font-medium text-gray-700 mb-3">Create new theme</div>
        <div class="flex items-end gap-3">
          <div class="flex-1">
            <label class="block text-xs text-gray-500 mb-0.5">Name</label>
            <input
              v-model="newThemeName"
              type="text"
              placeholder="e.g. dark-mode"
              class="input-base"
              @keydown.enter="handleCreateTheme"
            >
          </div>
          <div class="w-36">
            <label class="block text-xs text-gray-500 mb-0.5">Based on</label>
            <SearchSelect v-model="newThemeFrom" :options="themeFromOptions" placeholder="default" />
          </div>
          <button
            class="btn-primary"
            :disabled="!newThemeName.trim() || creatingTheme"
            @click="handleCreateTheme"
          >
            Create
          </button>
        </div>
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
            class="bg-white rounded-lg border border-gray-200 overflow-hidden transition-all hover:border-indigo-300 hover:shadow-md cursor-pointer"
            :class="themeUsage(t.slug).isSiteDefault ? 'border-indigo-400 ring-1 ring-indigo-100' : ''"
          >
            <!-- Preview area -->
            <div class="h-28 bg-gray-50 relative flex items-center justify-center overflow-hidden">
              <!-- Mini page mockup -->
              <div
                class="w-40 rounded shadow-sm p-2 transform scale-90"
                :class="t.slug.includes('dark') ? 'bg-gray-800' : 'bg-white'"
              >
                <div
                  class="h-1.5 rounded-full mb-1.5 w-3/5"
                  :class="t.slug.includes('dark') ? 'bg-gray-500' : 'bg-gray-800'"
                ></div>
                <div
                  class="h-6 rounded mb-1.5"
                  :class="t.slug.includes('dark') ? 'bg-gray-700' : 'bg-blue-50'"
                ></div>
                <div
                  class="h-1 rounded-full mb-1"
                  :class="t.slug.includes('dark') ? 'bg-gray-600' : 'bg-gray-200'"
                ></div>
                <div
                  class="h-1 rounded-full mb-1 w-4/5"
                  :class="t.slug.includes('dark') ? 'bg-gray-600' : 'bg-gray-200'"
                ></div>
                <div
                  class="h-1 rounded-full w-2/5"
                  :class="t.slug.includes('dark') ? 'bg-gray-600' : 'bg-gray-200'"
                ></div>
              </div>

              <!-- Badges -->
              <div class="absolute top-2 right-2 flex gap-1">
                <span
                  v-if="t.slug === 'default'"
                  class="px-1.5 py-0.5 rounded-full text-[10px] font-semibold bg-gray-100 text-gray-500"
                >Built-in</span>
                <span
                  v-if="themeUsage(t.slug).isSiteDefault"
                  class="px-1.5 py-0.5 rounded-full text-[10px] font-semibold bg-blue-50 text-blue-700"
                >Site Default</span>
                <span
                  v-else-if="themeUsage(t.slug).inUse"
                  class="px-1.5 py-0.5 rounded-full text-[10px] font-semibold bg-green-50 text-green-700"
                >In Use</span>
              </div>
            </div>

            <!-- Card body -->
            <div class="px-3 py-2.5">
              <div class="font-semibold text-sm text-gray-900">{{ t.slug }}</div>
              <div class="text-xs text-gray-400 flex items-center gap-2 mt-0.5">
                <span>{{ t.templates.length }} templates</span>
                <template v-if="themeUsage(t.slug).usedBy.length > 0">
                  <span class="text-gray-300">&middot;</span>
                  <span>{{ themeUsage(t.slug).usedBy.length }} {{ themeUsage(t.slug).usedBy.length === 1 ? 'space' : 'spaces' }}</span>
                </template>
              </div>
            </div>

            <!-- Card footer -->
            <div class="px-3 py-2 border-t border-gray-100 flex items-center justify-between">
              <span class="text-[11px] text-gray-300 truncate max-w-48">
                {{ themeUsage(t.slug).usedBy.length > 0 ? themeUsage(t.slug).usedBy.join(', ') : 'No spaces' }}
              </span>
              <div class="flex gap-0.5" @click.prevent.stop>
                <button
                  class="w-6 h-6 rounded flex items-center justify-center bg-transparent border-none cursor-pointer text-gray-300 hover:text-gray-600 hover:bg-gray-100 transition-colors"
                  title="Duplicate"
                  @click="handleDuplicateTheme(t.slug)"
                >
                  <div class="i-carbon-copy text-xs"></div>
                </button>
                <button
                  v-if="t.slug !== 'default' && !themeUsage(t.slug).inUse"
                  class="w-6 h-6 rounded flex items-center justify-center bg-transparent border-none cursor-pointer text-gray-300 hover:text-red-500 hover:bg-red-50 transition-colors"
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

      <!-- Empty search -->
      <div v-else-if="search" class="text-center py-8 text-gray-400 text-sm">
        No themes matching "{{ search }}"
      </div>

      <!-- Empty state -->
      <div v-else class="text-center py-12 text-gray-400">
        <div class="text-3xl mb-2">No themes yet</div>
        <p class="text-sm">Create your first theme to get started.</p>
      </div>
    </template>
  </div>
</template>
