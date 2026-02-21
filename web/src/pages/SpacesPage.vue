<script setup lang="ts">
import { ref, onMounted } from 'vue'
import {
  getSettings, listSpaces, listCategories,
  createSpace, updateSpace,
} from '../api/client'
import type { SpaceInfo, CategoryInfo } from '../api/types'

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
  <div class="px-8 py-5 bg-white border-b border-gray-200 flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-gray-900">Spaces</h1>
    <span v-if="!loading" class="text-sm text-gray-400">{{ spaces.length }} spaces</span>
    <div class="flex-1"></div>
    <button
      class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
      @click="showNewSpace = !showNewSpace"
    >
      <div class="i-carbon-add text-base"></div>
      {{ showNewSpace ? 'Cancel' : 'New Space' }}
    </button>
  </div>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading spaces...</div>

    <template v-else>
      <div class="max-w-xl">
        <div v-if="error" class="mb-4 px-4 py-3 rounded-lg bg-red-50 text-red-700 text-sm flex items-center gap-2">
          {{ error }}
          <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
        </div>

        <!-- New space form -->
        <div v-if="showNewSpace" class="mb-4 p-3 bg-gray-50 rounded-md">
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs text-gray-500 mb-0.5">Name</label>
              <input
                v-model="newSpaceName"
                type="text"
                placeholder="e.g. Anime"
                class="w-full px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
                @keydown.enter="handleCreateSpace"
              >
            </div>
            <div class="w-36">
              <label class="block text-xs text-gray-500 mb-0.5">Theme</label>
              <select
                v-model="newSpaceTheme"
                class="w-full px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
                <option value="">Site default</option>
                <option v-for="t in themes" :key="t" :value="t">{{ t }}</option>
              </select>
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
        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <div v-if="spaces.length === 0" class="text-sm text-gray-400 py-4 text-center">
            No spaces yet.
          </div>
          <div v-else class="divide-y divide-gray-100">
            <div
              v-for="sb in spaces"
              :key="sb.slug"
              class="py-2.5 flex items-center gap-3"
            >
              <div class="flex-1 min-w-0">
                <div class="text-sm font-medium text-gray-900">{{ sb.name }}</div>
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
        </div>
      </div>
    </template>
  </div>
</template>
