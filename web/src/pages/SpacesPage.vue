<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import {
  getSettings, listSpaces, listCategories,
  createSpace, updateSpace,
} from '@/api/client'
import type { SpaceInfo, CategoryInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const router = useRouter()

const spaces = ref<SpaceInfo[]>([])
const spaceCategories = ref<Record<string, CategoryInfo[]>>({})
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')

const showNewSpace = ref(false)
const newSpaceName = ref('')
const newSpaceTheme = ref('')
const creatingSpace = ref(false)

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, sbs] = await Promise.all([getSettings(), listSpaces()])
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  spaces.value = sbs

  const catResults = await Promise.all(
    sbs.map(sb => listCategories(sb.slug).then(cats => [sb.slug, cats] as const))
  )
  for (const [slug, cats] of catResults) {
    spaceCategories.value[slug] = cats
  }
}, error)

async function handleSpaceThemeChange(slug: string, theme: string) {
  try {
    const updated = await updateSpace(slug, { theme })
    const idx = spaces.value.findIndex(s => s.slug === slug)
    if (idx !== -1) spaces.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update space theme')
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create space')
  } finally {
    creatingSpace.value = false
  }
}

const themeOptions = computed(() => [
  { name: `Site default (${defaultTheme.value})`, slug: '' },
  ...themes.value.filter(t => t !== defaultTheme.value).map(t => ({ name: t, slug: t })),
])
</script>

<template>
  <PageHeader title="Spaces" :count="`${spaces.length} spaces`">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewSpace = !showNewSpace"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewSpace ? 'Cancel' : 'New Space' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading spaces..." />

    <template v-else>
      <div class="max-w-xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- New space form -->
        <div v-if="showNewSpace" class="mb-4 p-3 bg-admin-surface rounded-md">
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
                <SearchSelect v-model="newSpaceTheme" :options="themeOptions" placeholder="Site default" />
              </FormField>
            </div>
            <button
              class="btn-primary"
              :disabled="!newSpaceName.trim() || creatingSpace"
              @click="handleCreateSpace"
            >
              Create
            </button>
          </div>
        </div>

        <!-- Space list -->
        <SectionCard>
          <EmptyState v-if="spaces.length === 0" compact>No spaces yet.</EmptyState>
          <template v-else>
            <!-- Column headers -->
            <div class="flex items-center gap-3 pb-2 border-b border-admin-border text-[11px] font-semibold text-admin-muted uppercase tracking-wide">
              <div class="flex-1">Space</div>
              <div>Theme</div>
              <div class="w-20 text-right">Categories</div>
            </div>
            <div class="divide-y divide-admin-border">
              <ItemRow v-for="sb in spaces" :key="sb.slug">
                <div class="flex-1 min-w-0 cursor-pointer" @click="router.push(`/spaces/${sb.slug}`)">
                  <div class="text-sm font-medium text-admin-fg hover:text-admin-accent transition-colors">{{ sb.name }}</div>
                  <div class="text-xs text-admin-muted font-mono">{{ sb.slug }}</div>
                </div>
                <SearchSelect
                  :model-value="sb.theme ?? ''"
                  :options="themeOptions"
                  placeholder="Site default"
                  @update:model-value="(val: string | string[]) => handleSpaceThemeChange(sb.slug, val as string)"
                />
                <div class="w-20 text-right text-xs text-admin-muted">
                  {{ (spaceCategories[sb.slug]?.length ?? 0) === 1 ? '1 category' : `${spaceCategories[sb.slug]?.length ?? 0} categories` }}
                </div>
              </ItemRow>
            </div>
          </template>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
