<script setup lang="ts">
import { ref, computed, watch, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  getSettings, listSpaces,
  createSpace, updateSpace,
} from '@/api/client'
import type { SpaceInfo } from '@/api/types'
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
const route = useRoute()
const emit = defineEmits<{ 'space-created': [space: SpaceInfo] }>()
const { t } = useI18n()

const spaces = ref<SpaceInfo[]>([])
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')

const showNewSpace = computed({
  get: () => route.query.create === 'space',
  set: open => { void router.replace({ query: { ...route.query, create: open ? 'space' : undefined } }) },
})
const nameInput = ref<HTMLInputElement | null>(null)
const newSpaceName = ref('')
const newSpaceTheme = ref('')
const creatingSpace = ref(false)

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, sbs] = await Promise.all([getSettings(), listSpaces()])
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  spaces.value = sbs

}, error)

watch([showNewSpace, loading], async ([open, busy]) => {
  if (open && !busy) {
    await nextTick()
    nameInput.value?.focus()
  }
}, { immediate: true })

async function handleSpaceThemeChange(slug: string, theme: string) {
  try {
    const updated = await updateSpace(slug, { theme })
    const idx = spaces.value.findIndex(s => s.slug === slug)
    if (idx !== -1) spaces.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not update space theme. Try again.')
  }
}

async function _handleCreateSpace() {
  if (!newSpaceName.value.trim() || creatingSpace.value) return
  creatingSpace.value = true
  error.value = ''
  try {
    const sb = await createSpace({
      name: newSpaceName.value.trim(),
      theme: newSpaceTheme.value || undefined,
    })
    spaces.value.push(sb)
    emit('space-created', sb)
    newSpaceName.value = ''
    newSpaceTheme.value = ''
    showNewSpace.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create space. Try again.')
  } finally {
    creatingSpace.value = false
  }
}

const themeOptions = computed(() => [
  { name: t('pages.spacesPage.siteDefault', { value: defaultTheme.value }), slug: '' },
  ...themes.value.filter(x => x !== defaultTheme.value).map(x => ({ name: x, slug: x })),
])
</script>

<template>
  <PageHeader class="flex-wrap" :title="t('pages.spacesPage.title')" :count="t('pages.spacesPage.count', { n: spaces.length })">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewSpace = !showNewSpace"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewSpace ? t('pages.spacesPage.cancel') : t('pages.spacesPage.newSpace') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.spacesPage.loading')" />

    <template v-else>
      <div class="max-w-xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- New space form -->
        <form v-if="showNewSpace" class="mb-4 p-3 bg-admin-surface rounded-md" @submit.prevent="_handleCreateSpace">
          <div class="flex flex-col sm:flex-row sm:items-end gap-3">
            <div class="flex-1 min-w-0">
              <FormField v-slot="{ id }" :label="t('pages.spacesPage.form.labelName')">
                <input
                  :id="id"
                  ref="nameInput"
                  v-model="newSpaceName"
                  :disabled="creatingSpace"
                  type="text"
                  :placeholder="t('pages.spacesPage.form.namePlaceholder')"
                  class="input-base"
                >
              </FormField>
            </div>
            <div class="w-full sm:w-36">
              <FormField :label="t('pages.spacesPage.form.labelTheme')">
                <SearchSelect :aria-label="t('pages.spacesPage.form.labelTheme')" :disabled="creatingSpace" v-model="newSpaceTheme" :options="themeOptions" :placeholder="t('pages.spacesPage.form.siteDefault', { value: defaultTheme })" />
              </FormField>
            </div>
            <button
              class="btn-primary"
              :disabled="!newSpaceName.trim() || creatingSpace"
              type="submit"
            >
              {{ t('pages.spacesPage.form.create') }}
            </button>
          </div>
        </form>

        <!-- Space list -->
        <SectionCard>
          <EmptyState v-if="spaces.length === 0" compact>{{ t('pages.spacesPage.empty') }}</EmptyState>
          <div v-else class="spaces-list">
            <!-- Column headers -->
            <div class="spaces-head flex items-center gap-3 pb-2 border-b border-admin-border text-[11px] font-semibold text-admin-muted uppercase tracking-wide">
              <div class="flex-1">{{ t('pages.spacesPage.colSpace') }}</div>
              <div>{{ t('pages.spacesPage.colTheme') }}</div>
              <div class="w-20 text-right">{{ t('pages.spacesPage.colCategories') }}</div>
            </div>
            <div class="divide-y divide-admin-border">
              <ItemRow v-for="sb in spaces" :key="sb.slug" class="space-row">
                <div class="space-name flex-1 min-w-0 cursor-pointer" @click="router.push(`/s/${sb.slug}`)">
                  <div class="text-sm font-medium text-admin-fg hover:text-admin-accent transition-colors">{{ sb.name }}</div>
                  <div class="text-xs text-admin-muted font-mono">{{ sb.slug }}</div>
                </div>
                <div class="space-theme">
                  <span class="space-theme-label data-card-label text-xs">{{ t('pages.spacesPage.colTheme') }}</span>
                  <SearchSelect
                    full-width
                    :model-value="sb.theme ?? ''"
                    :options="themeOptions"
                    :placeholder="t('pages.spacesPage.form.siteDefault', { value: defaultTheme })"
                    @update:model-value="(val: string | string[]) => handleSpaceThemeChange(sb.slug, val as string)"
                  />
                </div>
                <div class="space-count w-20 text-right text-xs text-admin-muted">
                  {{ t('pages.spacesPage.categoryCount', { n: sb.category_count }) }}
                </div>
              </ItemRow>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>
</template>

<style scoped>
.spaces-list { container: spaces-list / inline-size; }
.space-name { overflow-wrap: anywhere; }
.space-theme { display: flex; }
.space-theme-label { display: none; }
@container spaces-list (max-width: 30rem) {
  .spaces-head { display: none; }
  .space-row { flex-direction: column; align-items: stretch; gap: 8px; }
  .space-name { flex: none; min-height: 44px; }
  .space-theme { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; gap: 12px; }
  .space-theme-label { display: block; }
  .space-theme :deep(.select-trigger) { min-height: 44px; }
  .space-count { width: auto; text-align: left; }
}
</style>
