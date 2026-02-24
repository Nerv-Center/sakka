<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getSpace, updateSpace, getSettings,
} from '../api/client'
import type { SpaceInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import SectionCard from '../components/ui/SectionCard.vue'

const route = useRoute()
const router = useRouter()
const slug = route.params.slug as string

const space = ref<SpaceInfo | null>(null)
const themes = ref<string[]>([])
const defaultTheme = ref('default')
const loading = ref(true)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved'>('idle')

const spaceName = ref('')
const spaceDescription = ref('')
const spaceTheme = ref('')

onMounted(async () => {
  try {
    const [spaceData, settings] = await Promise.all([
      getSpace(slug),
      getSettings(),
    ])
    space.value = spaceData
    spaceName.value = spaceData.name
    spaceDescription.value = spaceData.description ?? ''
    spaceTheme.value = spaceData.theme ?? ''
    themes.value = settings.themes
    defaultTheme.value = settings.config.default_theme ?? 'default'
  } catch (e: any) {
    error.value = e.message || 'Failed to load space'
  } finally {
    loading.value = false
  }
})

const isDirty = computed(() => {
  if (!space.value) return false
  if (spaceName.value !== space.value.name) return true
  if (spaceDescription.value !== (space.value.description ?? '')) return true
  if (spaceTheme.value !== (space.value.theme ?? '')) return true
  return false
})

const styleEditorUrl = computed(() => {
  const theme = spaceTheme.value || defaultTheme.value
  return `/themes/${theme}?space=${slug}`
})

const overrideCount = computed(() => {
  const style = space.value?.style
  if (!style) return 0
  return Object.keys(style).length
})

async function save() {
  if (saving.value || !isDirty.value) return
  saving.value = true
  error.value = ''

  try {
    const updated = await updateSpace(slug, {
      name: spaceName.value,
      description: spaceDescription.value || undefined,
      theme: spaceTheme.value || undefined,
    })
    space.value = updated
    saveStatus.value = 'saved'
  } catch (e: any) {
    error.value = e.message || 'Save failed'
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <PageHeader :title="loading ? 'Loading...' : spaceName || slug">
    <template #actions>
      <button
        class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
        @click="router.push('/spaces')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        Spaces
      </button>
      <div class="flex-1"></div>
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved' && !isDirty">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
        :disabled="!isDirty || saving"
        @click="save"
      >
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading space...</div>

    <template v-else>
      <div class="max-w-xl space-y-4">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <SectionCard>
          <h3 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-3">Info</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-gray-500 block mb-1">Name</label>
              <input
                v-model="spaceName"
                type="text"
                class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
            </div>
            <div>
              <label class="text-xs text-gray-500 block mb-1">Description</label>
              <input
                v-model="spaceDescription"
                type="text"
                placeholder="Optional description"
                class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-3">Appearance</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-gray-500 block mb-1">Theme</label>
              <select
                v-model="spaceTheme"
                class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
                <option value="">Site default ({{ defaultTheme }})</option>
                <option v-for="t in themes.filter(t => t !== defaultTheme)" :key="t" :value="t">{{ t }}</option>
              </select>
            </div>
            <div class="flex items-center gap-2 pt-1">
              <button
                class="text-sm text-indigo-500 hover:text-indigo-700 bg-transparent border-none cursor-pointer px-0 flex items-center gap-1"
                @click="router.push(styleEditorUrl)"
              >
                Edit style overrides
                <span v-if="overrideCount > 0" class="text-[10px] bg-indigo-100 text-indigo-600 px-1.5 py-0.5 rounded-full">
                  {{ overrideCount }}
                </span>
                <div class="i-carbon-arrow-right text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
