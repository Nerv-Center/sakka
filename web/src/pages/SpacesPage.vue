<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import {
  getSettings, listSpaces, listCategories,
  createSpace, updateSpace,
} from '../api/client'
import type { SpaceInfo, CategoryInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import FormField from '../components/ui/FormField.vue'
import SectionCard from '../components/ui/SectionCard.vue'

const router = useRouter()

const spaces = ref<SpaceInfo[]>([])
const spaceCategories = ref<Record<string, CategoryInfo[]>>({})
const themes = ref<string[]>([])

const showNewSpace = ref(false)
const newSpaceName = ref('')
const newSpaceTheme = ref('')
const creatingSpace = ref(false)

const loading = ref(true)
const error = ref('')

onMounted(async () => {
  try {
    const [settings, sbs] = await Promise.all([getSettings(), listSpaces()])
    themes.value = settings.themes
    spaces.value = sbs

    const catResults = await Promise.all(
      sbs.map(sb => listCategories(sb.slug).then(cats => [sb.slug, cats] as const))
    )
    for (const [slug, cats] of catResults) {
      spaceCategories.value[slug] = cats
    }
  } catch (e: any) {
    error.value = e.message || 'Failed to load spaces'
  } finally {
    loading.value = false
  }
})

async function handleSpaceThemeChange(slug: string, theme: string) {
  try {
    const updated = await updateSpace(slug, { theme })
    const idx = spaces.value.findIndex(s => s.slug === slug)
    if (idx !== -1) spaces.value[idx] = updated
  } catch (e: any) {
    error.value = e.message || 'Failed to update space theme'
  }
}

async function handleCreateSpace() {
  if (!newSpaceName.value.trim()) return
  creatingSpace.value = true
  error.value = ''
  try {
    const sb = await createSpace({
      name: newSpaceName.value.trim(),
      theme: newSpaceTheme.value || undefined,
    })
    spaces.value.push(sb)
    spaceCategories.value[sb.slug] = []
    newSpaceName.value = ''
    newSpaceTheme.value = ''
    showNewSpace.value = false
  } catch (e: any) {
    error.value = e.message || 'Failed to create space'
  } finally {
    creatingSpace.value = false
  }
}
</script>

<template>
  <PageHeader title="Spaces" :count="`${spaces.length} spaces`">
    <template #actions>
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
        @click="showNewSpace = !showNewSpace"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewSpace ? 'Cancel' : 'New Space' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading spaces...</div>

    <template v-else>
      <div class="max-w-xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- New space form -->
        <div v-if="showNewSpace" class="mb-4 p-3 bg-gray-50 rounded-md">
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <FormField label="Name">
                <input
                  v-model="newSpaceName"
                  type="text"
                  placeholder="e.g. Anime"
                  class="input-base"
                  @keydown.enter="handleCreateSpace"
                >
              </FormField>
            </div>
            <div class="w-36">
              <FormField label="Theme">
                <select v-model="newSpaceTheme" class="input-base">
                  <option value="">Site default</option>
                  <option v-for="t in themes" :key="t" :value="t">{{ t }}</option>
                </select>
              </FormField>
            </div>
            <button
              class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
              :disabled="!newSpaceName.trim() || creatingSpace"
              @click="handleCreateSpace"
            >
              Create
            </button>
          </div>
        </div>

        <!-- Space list -->
        <SectionCard>
          <div v-if="spaces.length === 0" class="text-sm text-gray-400 py-4 text-center">
            No spaces yet.
          </div>
          <div v-else class="divide-y divide-gray-100">
            <div
              v-for="sb in spaces"
              :key="sb.slug"
              class="py-2.5 flex items-center gap-3"
            >
              <div class="flex-1 min-w-0 cursor-pointer" @click="router.push(`/spaces/${sb.slug}`)">
                <div class="text-sm font-medium text-gray-900 hover:text-indigo-600 transition-colors">{{ sb.name }}</div>
                <div class="text-xs text-gray-400 font-mono">{{ sb.slug }}</div>
              </div>
              <select
                :value="sb.theme ?? ''"
                @change="handleSpaceThemeChange(sb.slug, ($event.target as HTMLSelectElement).value)"
                class="px-2 py-0.5 text-xs rounded border border-gray-200 bg-white outline-none focus:border-indigo-400"
              >
                <option value="">Site default</option>
                <option v-for="t in themes" :key="t" :value="t">{{ t }}</option>
              </select>
              <div class="text-xs text-gray-400">
                {{ spaceCategories[sb.slug]?.length ?? 0 }} categories
              </div>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
