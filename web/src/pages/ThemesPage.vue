<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import {
  getSettings, listThemes, listSpaces,
  createTheme, deleteTheme,
} from '../api/client'
import type { ThemeInfo, SpaceInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import SectionCard from '../components/ui/SectionCard.vue'
import SearchSelect from '../components/SearchSelect.vue'

const themeList = ref<ThemeInfo[]>([])
const defaultTheme = ref('')
const spaces = ref<SpaceInfo[]>([])

const showNewTheme = ref(false)
const newThemeName = ref('')
const newThemeFrom = ref('')
const creatingTheme = ref(false)
const deletingTheme = ref('')

const loading = ref(true)
const error = ref('')

onMounted(async () => {
  try {
    const [settings, thms, sbs] = await Promise.all([
      getSettings(), listThemes(), listSpaces(),
    ])
    defaultTheme.value = settings.config.default_theme ?? ''
    themeList.value = thms
    spaces.value = sbs
  } catch (e: any) {
    error.value = e.message || 'Failed to load themes'
  } finally {
    loading.value = false
  }
})

function isThemeInUse(slug: string): boolean {
  const siteTheme = defaultTheme.value || 'default'
  if (siteTheme === slug) return true
  return spaces.value.some(s => s.theme === slug)
}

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
  } catch (e: any) {
    error.value = e.message || 'Failed to create theme'
  } finally {
    creatingTheme.value = false
  }
}

async function handleDeleteTheme(slug: string) {
  deletingTheme.value = slug
  error.value = ''
  try {
    await deleteTheme(slug)
    themeList.value = themeList.value.filter(t => t.slug !== slug)
  } catch (e: any) {
    error.value = e.message || 'Failed to delete theme'
  } finally {
    deletingTheme.value = ''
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
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
        @click="showNewTheme = !showNewTheme"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewTheme ? 'Cancel' : 'New Theme' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading themes...</div>

    <template v-else>
      <div class="max-w-xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- New theme form -->
        <div v-if="showNewTheme" class="mb-4 p-3 bg-gray-50 rounded-md">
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
              class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
              :disabled="!newThemeName.trim() || creatingTheme"
              @click="handleCreateTheme"
            >
              Create
            </button>
          </div>
        </div>

        <!-- Theme list -->
        <SectionCard>
          <div v-if="themeList.length === 0" class="text-sm text-gray-400 py-4 text-center">
            No themes found.
          </div>
          <div v-else class="divide-y divide-gray-100">
            <div
              v-for="t in themeList"
              :key="t.slug"
              class="py-2.5 flex items-center gap-3"
            >
              <router-link
                :to="`/themes/${t.slug}`"
                class="flex-1 min-w-0 cursor-pointer hover:text-indigo-600 transition-colors"
              >
                <div class="text-sm font-medium text-gray-900 flex items-center gap-1.5">
                  {{ t.slug }}
                  <span v-if="t.slug === 'default'" class="text-[10px] text-gray-400 font-normal flex items-center gap-0.5">
                    <span class="i-carbon-locked text-[10px]"></span>built-in
                  </span>
                </div>
                <div class="text-xs text-gray-400">{{ t.templates.length }} templates</div>
              </router-link>
              <button
                v-if="t.slug !== 'default'"
                class="text-xs text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer disabled:opacity-30 disabled:cursor-not-allowed"
                :disabled="isThemeInUse(t.slug) || deletingTheme === t.slug"
                :title="isThemeInUse(t.slug) ? 'Theme is in use' : 'Delete theme'"
                @click.stop="handleDeleteTheme(t.slug)"
              >
                {{ deletingTheme === t.slug ? 'Deleting...' : 'Delete' }}
              </button>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
