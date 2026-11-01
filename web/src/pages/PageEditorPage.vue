<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getPage } from '@/api/client'
import { toErrorMessage } from '@/utils/error'
import SectionPageEditor from '@/components/page-editor/SectionPageEditor.vue'
import LegacyPageEditor from '@/components/page-editor/LegacyPageEditor.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const route = useRoute()
const { t } = useI18n()
const mode = ref<string | null>(null)
const error = ref('')
let sequence = 0
watch(() => String(route.params.slug), async slug => {
  const request = ++sequence
  mode.value = null; error.value = ''
  try { const page = await getPage(slug); if (request === sequence) mode.value = page.mode }
  catch (e) { if (request === sequence) error.value = toErrorMessage(e, 'Could not load page. Reload the page to try again.') }
}, { immediate: true })
</script>

<template>
  <ErrorBanner v-if="error" :message="error" class="m-4" />
  <LoadingPlaceholder v-else-if="mode === null" :text="t('common.loading')" />
  <SectionPageEditor v-else-if="mode === 'sections'" :key="String(route.params.slug)" :slug="String(route.params.slug)" />
  <LegacyPageEditor v-else :key="String(route.params.slug)" />
</template>
