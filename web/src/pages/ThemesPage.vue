<script setup lang="ts">
import { ref, computed } from 'vue'
import {
  getSettings, listThemes, listSpaces,
  createTheme, deleteTheme,
} from '@/api/client'
import type { ThemeInfo, SpaceInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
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

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, thms, sbs] = await Promise.all([
    getSettings(), listThemes(), listSpaces(),
  ])
  defaultTheme.value = settings.config.default_theme ?? ''
  themeList.value = thms
  spaces.value = sbs
}, error)

function themeUsage(slug: string): { inUse: boolean; isSiteDefault: boolean; spaceCount: number } {
  const siteTheme = defaultTheme.value || 'default'
  const isSiteDefault = siteTheme === slug
  const spaceCount = spaces.value.filter(s => s.theme === slug).length
  return { inUse: isSiteDefault || spaceCount > 0, isSiteDefault, spaceCount }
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create theme')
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete theme')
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
              class="btn-primary"
              :disabled="!newThemeName.trim() || creatingTheme"
              @click="handleCreateTheme"
            >
              Create
            </button>
          </div>
        </div>

        <!-- Theme list -->
        <SectionCard divided>
          <EmptyState v-if="themeList.length === 0" compact>No themes found.</EmptyState>
          <template v-else>
            <ItemRow v-for="t in themeList" :key="t.slug">
              <router-link
                :to="`/themes/${t.slug}`"
                class="flex-1 min-w-0 cursor-pointer no-underline hover:text-indigo-600 transition-colors"
              >
                <div class="text-sm font-medium text-gray-900 flex items-center gap-1.5">
                  {{ t.slug }}
                  <span v-if="t.slug === 'default'" class="text-[10px] text-gray-400 font-normal flex items-center gap-0.5">
                    <span class="i-carbon-locked text-[10px]"></span>built-in
                  </span>
                </div>
                <div class="text-xs text-gray-400 flex items-center gap-2">
                  <span>{{ t.templates.length }} templates</span>
                  <span v-if="themeUsage(t.slug).spaceCount > 0" class="text-gray-300">&middot;</span>
                  <span v-if="themeUsage(t.slug).spaceCount > 0">
                    {{ themeUsage(t.slug).spaceCount }} {{ themeUsage(t.slug).spaceCount === 1 ? 'space' : 'spaces' }}
                  </span>
                </div>
              </router-link>
              <template v-if="t.slug !== 'default'">
                <span
                  v-if="themeUsage(t.slug).inUse"
                  class="text-[10px] text-gray-400 flex items-center gap-1 shrink-0"
                >
                  <span class="i-carbon-locked text-[10px]"></span>
                  {{ themeUsage(t.slug).isSiteDefault ? 'site default' : 'in use' }}
                </span>
                <button
                  v-else
                  title="Delete theme"
                  class="btn-danger"
                  :disabled="deletingTheme === t.slug"
                  @click.stop="handleDeleteTheme(t.slug)"
                >
                  {{ deletingTheme === t.slug ? 'Deleting...' : 'Delete' }}
                </button>
              </template>
            </ItemRow>
          </template>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
