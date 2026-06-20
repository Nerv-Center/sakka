<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listPages, listPageTemplates, createPage, deletePage, triggerBuild } from '@/api/client'
import type { PageSummary, PageTemplate } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const router = useRouter()
const { t } = useI18n()
const error = ref('')
const pages = ref<PageSummary[]>([])
const templates = ref<PageTemplate[]>([])
const showNewModal = ref(false)
const newSlug = ref('')
const newTitle = ref('')
const newTemplate = ref('')
const creating = ref(false)

const { loading } = usePageLoad(async () => {
  pages.value = await listPages()
}, error)

async function openNewModal() {
  if (templates.value.length === 0) {
    templates.value = await listPageTemplates()
  }
  newSlug.value = ''
  newTitle.value = ''
  newTemplate.value = templates.value[0]?.id || 'blank-block'
  showNewModal.value = true
}

async function doCreate() {
  if (!newSlug.value.trim() || !newTitle.value.trim()) return
  creating.value = true
  try {
    const result = await createPage({
      slug: newSlug.value.trim(),
      title: newTitle.value.trim(),
      template: newTemplate.value,
    })
    showNewModal.value = false
    router.push(`/pages/${result.slug}`)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create page')
  } finally {
    creating.value = false
  }
}

const deleteAction = useConfirmAction<PageSummary>()

function askDelete(page: PageSummary) {
  deleteAction.request(page)
}

async function executeDelete() {
  await deleteAction.execute(async (page) => {
    await deletePage(page.slug)
    await triggerBuild()
    pages.value = pages.value.filter(p => p.slug !== page.slug)
  })
}

const canCreate = computed(() => newSlug.value.trim() && newTitle.value.trim())
</script>

<template>
  <PageHeader :title="t('pages.pagesPage.title')">
    <template #actions>
      <button class="btn-primary text-xs" @click="openNewModal">
        <span class="i-carbon-add mr-1" />{{ t('pages.pagesPage.newPage') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" />

      <EmptyState v-if="pages.length === 0" icon="i-carbon-document-blank">
        <p class="text-sm text-white/50">{{ t('pages.pagesPage.empty') }}</p>
      </EmptyState>

      <div v-else class="max-w-2xl space-y-1">
        <router-link
          v-for="page in pages" :key="page.slug"
          :to="`/pages/${page.slug}`"
          class="flex items-center justify-between px-4 py-3 rounded-lg hover:bg-admin-surface/5 transition-colors group"
        >
          <div class="flex items-center gap-3 min-w-0">
            <span class="i-carbon-document text-white/30 text-lg flex-shrink-0" />
            <div class="min-w-0">
              <div class="text-sm font-medium truncate">{{ page.title }}</div>
              <div class="text-xs text-white/40">/{{ page.slug }}</div>
            </div>
          </div>
          <div class="flex items-center gap-2">
            <Badge v-if="page.in_nav" variant="info" size="sm">nav</Badge>
            <Badge :variant="page.mode === 'block' ? 'default' : 'warning'" size="sm">
              {{ page.mode }}
            </Badge>
            <button
              class="opacity-0 group-hover:opacity-60 hover:!opacity-100 text-red-400 p-1 transition-opacity"
              :title="t('pages.pagesPage.deletePage')"
              @click.prevent="askDelete(page)"
            >
              <span class="i-carbon-trash-can text-sm" />
            </button>
          </div>
        </router-link>
      </div>
    </template>
  </div>

  <!-- New Page Modal -->
  <BaseModal v-if="showNewModal" :title="t('pages.pagesPage.newPageModal.title')" @close="showNewModal = false">
    <div class="space-y-4">
      <div>
        <label class="block text-xs text-white/50 mb-1">{{ t('pages.pagesPage.newPageModal.labelTitle') }}</label>
        <input v-model="newTitle" type="text" class="input-base w-full" :placeholder="t('pages.pagesPage.newPageModal.placeholderTitle')" autofocus>
      </div>
      <div>
        <label class="block text-xs text-white/50 mb-1">{{ t('pages.pagesPage.newPageModal.labelUrlPath') }}</label>
        <div class="flex items-center gap-1">
          <span class="text-white/30 text-sm">/</span>
          <input v-model="newSlug" type="text" class="input-base flex-1" :placeholder="t('pages.pagesPage.newPageModal.placeholderSlug')">
        </div>
      </div>
      <div>
        <label class="block text-xs text-white/50 mb-1">{{ t('pages.pagesPage.newPageModal.labelTemplate') }}</label>
        <select v-model="newTemplate" class="input-base w-full">
          <option v-for="tmpl in templates" :key="tmpl.id" :value="tmpl.id">{{ tmpl.name }}</option>
        </select>
      </div>
    </div>
    <template #footer>
      <button class="btn-secondary text-xs" @click="showNewModal = false">{{ t('pages.pagesPage.newPageModal.cancel') }}</button>
      <button class="btn-primary text-xs" :disabled="!canCreate || creating" @click="doCreate">
        {{ creating ? t('pages.pagesPage.newPageModal.creating') : t('pages.pagesPage.newPageModal.create') }}
      </button>
    </template>
  </BaseModal>

  <!-- Delete Confirmation -->
  <ConfirmModal
    v-if="deleteAction.pending.value"
    :title="t('pages.pagesPage.deleteModal.title')"
    :message="t('pages.pagesPage.deleteModal.message', { slug: deleteAction.pending.value?.slug })"
    :confirm-label="t('pages.pagesPage.deleteModal.confirm')"
    variant="danger"
    @confirm="executeDelete"
    @cancel="deleteAction.cancel"
  />
</template>
