<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { getSettings, updateSettings } from '../api/client'

const title = ref('')
const baseUrl = ref('')
const description = ref('')
const defaultTheme = ref('')
const postsPerPage = ref(10)
const themes = ref<string[]>([])

const loading = ref(true)
const saving = ref(false)
const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
const error = ref('')

onMounted(async () => {
  try {
    const settings = await getSettings()
    title.value = settings.config.title
    baseUrl.value = settings.config.base_url
    description.value = settings.config.description ?? ''
    defaultTheme.value = settings.config.default_theme ?? ''
    postsPerPage.value = settings.config.posts_per_page ?? 10
    themes.value = settings.themes
  } catch (e: any) {
    error.value = e.message || 'Failed to load settings'
  } finally {
    loading.value = false
  }
})

async function saveSettings() {
  saving.value = true
  error.value = ''
  saveStatus.value = 'idle'
  try {
    await updateSettings({
      title: title.value,
      base_url: baseUrl.value,
      description: description.value || undefined,
      default_theme: defaultTheme.value || undefined,
      posts_per_page: postsPerPage.value,
    })
    saveStatus.value = 'saved'
    setTimeout(() => { saveStatus.value = 'idle' }, 3000)
  } catch (e: any) {
    error.value = e.message || 'Save failed'
    saveStatus.value = 'error'
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="px-8 py-5 bg-white border-b border-gray-200 flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-gray-900">Settings</h1>
    <div class="flex-1"></div>
    <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
    <button
      class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
      :disabled="saving || loading"
      @click="saveSettings"
    >
      {{ saving ? 'Saving...' : 'Save' }}
    </button>
  </div>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading settings...</div>

    <template v-else>
      <div class="max-w-xl">
        <div v-if="error" class="mb-4 px-4 py-3 rounded-lg bg-red-50 text-red-700 text-sm flex items-center gap-2">
          {{ error }}
          <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
        </div>

        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <h2 class="text-sm font-semibold text-gray-900 mb-4">Site Settings</h2>

          <div class="space-y-3.5">
            <div>
              <label class="block text-xs text-gray-500 mb-1">Site Title</label>
              <input
                v-model="title"
                type="text"
                class="w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
            </div>

            <div>
              <label class="block text-xs text-gray-500 mb-1">Base URL</label>
              <input
                v-model="baseUrl"
                type="text"
                placeholder="https://example.com"
                class="w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 font-mono"
              >
              <div class="text-[10px] text-gray-400 mt-0.5">Used for generating absolute URLs in feeds and sitemaps</div>
            </div>

            <div>
              <label class="block text-xs text-gray-500 mb-1">Description</label>
              <textarea
                v-model="description"
                rows="2"
                class="w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 resize-y"
              ></textarea>
            </div>

            <div class="flex gap-4">
              <div class="flex-1">
                <label class="block text-xs text-gray-500 mb-1">Theme</label>
                <select
                  v-model="defaultTheme"
                  class="w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
                >
                  <option value="">Default</option>
                  <option v-for="t in themes" :key="t" :value="t">{{ t }}</option>
                </select>
              </div>
              <div class="w-32">
                <label class="block text-xs text-gray-500 mb-1">Posts Per Page</label>
                <input
                  v-model.number="postsPerPage"
                  type="number"
                  min="1"
                  max="100"
                  class="w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
                >
              </div>
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>
