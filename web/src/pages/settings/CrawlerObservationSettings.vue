<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getCrawlerObservationStatus, patchInstanceSettings } from '@/api/client'
import type { CrawlerObservationStatus } from '@/api/types'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

const props = defineProps<{ initialValues: Record<string, unknown> }>()
const emit = defineEmits<{ committed: [change: { key: string; value: unknown }] }>()
const { t } = useI18n()

const defaults: Record<string, unknown> = {
  'crawler.observation_mode': 'observe',
  'crawler.observation_requests': 240,
  'crawler.observation_documents': 60,
  'crawler.observation_mib': 20,
  'crawler.observation_concurrent': 8,
}
const limits = [
  { key: 'crawler.observation_requests', min: 1, max: 100_000 },
  { key: 'crawler.observation_documents', min: 1, max: 500 },
  { key: 'crawler.observation_mib', min: 1, max: 1_024 },
  { key: 'crawler.observation_concurrent', min: 1, max: 128 },
] as const

const values = ref<Record<string, unknown>>({ ...defaults, ...props.initialValues })
const status = ref<CrawlerObservationStatus | null>(null)
const statusLoading = ref(true)
const statusError = ref('')
const limitsOpen = ref(false)

watch(() => props.initialValues, next => {
  values.value = { ...defaults, ...next }
}, { deep: true })

async function loadStatus(): Promise<void> {
  statusLoading.value = true
  statusError.value = ''
  try {
    status.value = await getCrawlerObservationStatus()
  } catch (cause) {
    statusError.value = toErrorMessage(cause, t('settings.crawlerObservation.statusLoadFailed'))
  } finally {
    statusLoading.value = false
  }
}

async function commitSetting(key: string, next: unknown): Promise<void> {
  await patchInstanceSettings({ [key]: next })
  values.value = { ...values.value, [key]: next }
  emit('committed', { key, value: next })
  // Status is a separate, best-effort snapshot. Its failure must not turn a
  // successful settings write into a failed row or roll the new value back.
  await loadStatus()
}

function providerLabel(provider: CrawlerObservationStatus['providers'][number]['provider']): string {
  return t(`settings.crawlerObservation.providers.${provider}`)
}

onMounted(loadStatus)
</script>

<template>
  <section data-setting-id="crawler-observation">
    <SectionCard
      :title="t('settings.crawlerObservation.title')"
      :description="t('settings.crawlerObservation.description')"
    >
      <p class="observation-notice text-xs rounded-md px-3 py-2 mb-3">
        {{ t('settings.crawlerObservation.accessUnchanged') }}
      </p>

      <SettingRow
        key-name="crawler.observation_mode"
        :scope="INSTANCE_SCOPE"
        :initial-value="values['crawler.observation_mode']"
        :commit-fn="next => commitSetting('crawler.observation_mode', next)"
        undoable
      />

      <div class="border-t border-admin-border pt-3 mt-3">
        <p v-if="statusLoading" role="status" class="text-xs text-admin-muted">
          {{ t('settings.crawlerObservation.loadingStatus') }}
        </p>
        <div v-else-if="statusError" role="alert" data-testid="observation-status-error" class="text-xs text-admin-danger space-y-2">
          <p>{{ statusError }}</p>
          <button type="button" class="link-inline" data-testid="observation-status-retry" @click="loadStatus">
            {{ t('settings.row.retry') }}
          </button>
        </div>
        <div v-else-if="status" data-testid="observation-status" class="space-y-2 text-xs text-admin-muted">
          <p>{{ t('settings.crawlerObservation.statusSummary', {
            responses: status.observation.observed_responses,
            buckets: status.observation.tracked_buckets,
            queued: status.observation.queued_events,
          }) }}</p>
          <p v-if="status.observation.dropped_events || status.observation.untracked_buckets" class="text-admin-warning">
            {{ t('settings.crawlerObservation.capacitySummary', {
              dropped: status.observation.dropped_events,
              untracked: status.observation.untracked_buckets,
            }) }}
          </p>
          <ul v-if="status.providers.length" class="flex flex-wrap gap-x-4 gap-y-1 list-none m-0 p-0" :aria-label="t('settings.crawlerObservation.identitySources')">
            <li v-for="provider in status.providers" :key="provider.provider">
              <span class="text-admin-fg">{{ providerLabel(provider.provider) }}</span>
              · {{ t(`settings.crawlerObservation.availability.${provider.availability}`) }}
              <span v-if="provider.entry_count"> · {{ t('settings.crawlerObservation.addressCount', { count: provider.entry_count }) }}</span>
            </li>
          </ul>
        </div>
      </div>

      <RouterLink
        :to="{ path: '/admin/logs', query: { category: 'audit', search: 'crawler.observation' } }"
        class="inline-flex text-xs text-admin-accent underline underline-offset-3 mt-3"
      >
        {{ t('settings.crawlerObservation.viewFindings') }}
      </RouterLink>

      <DisclosureSection
        v-model:open="limitsOpen"
        data-testid="observation-limits-toggle"
        class="mt-4"
        flush
        size="sm"
        :title="t('settings.crawlerObservation.limitsTitle')"
        :subtitle="t('settings.crawlerObservation.window')"
      >
        <p class="text-xs text-admin-muted mb-2">{{ t('settings.crawlerObservation.limitScope') }}</p>
        <SettingRow
          v-for="limit in limits"
          :key="limit.key"
          :key-name="limit.key"
          :scope="INSTANCE_SCOPE"
          :initial-value="values[limit.key]"
          :numeric-min="limit.min"
          :numeric-max="limit.max"
          :commit-fn="next => commitSetting(limit.key, next)"
          undoable
        />
        <p class="text-xs text-admin-muted mt-3">{{ t('settings.crawlerObservation.scaling') }}</p>
        <p class="text-xs text-admin-muted mt-1">{{ t('settings.crawlerObservation.documentsScope') }}</p>
      </DisclosureSection>
    </SectionCard>
  </section>
</template>

<style scoped>
.observation-notice {
  color: var(--admin-accent);
  background: var(--admin-accent-soft);
}
.link-inline {
  color: var(--admin-accent);
  text-decoration: underline;
  text-underline-offset: 2px;
}
</style>
