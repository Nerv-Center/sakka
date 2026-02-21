<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { getSettings, updateSettings } from '../../api/client'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'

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
  <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading settings...</div>

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Site Settings">
        <div class="space-y-3.5">
          <FormField label="Site Title">
            <input v-model="title" type="text" class="input-base">
          </FormField>

          <FormField label="Base URL" hint="Used for generating absolute URLs in feeds and sitemaps">
            <input
              v-model="baseUrl"
              type="text"
              placeholder="https://example.com"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Description">
            <textarea
              v-model="description"
              rows="2"
              class="input-base resize-y"
            ></textarea>
          </FormField>

          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Theme">
                <select v-model="defaultTheme" class="input-base">
                  <option value="">Default</option>
                  <option v-for="t in themes" :key="t" :value="t">{{ t }}</option>
                </select>
              </FormField>
            </div>
            <div class="w-32">
              <FormField label="Posts Per Page">
                <input
                  v-model.number="postsPerPage"
                  type="number"
                  min="1"
                  max="100"
                  class="input-base"
                >
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <div class="mt-4 flex items-center gap-3">
        <button
          class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
          :disabled="saving || loading"
          @click="saveSettings"
        >
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
