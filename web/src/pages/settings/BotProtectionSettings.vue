<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount, useId } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings, patchInstanceSettings, getRobotsPreview } from '@/api/client'
import type { RobotsPreviewResponse } from '@/api/types'
import { INSTANCE_SCOPE } from '@/settings/scope'
import type { ConfirmRequest } from '@/composables/useSettingCommit'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import CanaryVerification from './CanaryVerification.vue'
import CrawlerObservationSettings from './CrawlerObservationSettings.vue'

const { t } = useI18n()
type Policy = RobotsPreviewResponse['policy']
type Flags = RobotsPreviewResponse['effective']
const policies = ['open', 'standard', 'restrictive', 'lockdown', 'custom'] as const satisfies readonly Policy[]
const groups = [
  { id: 'search', fields: [{ key: 'crawler.seo_index', flag: 'seo_index', on: 'allowed', off: 'blocked' }] },
  { id: 'ai', fields: [
    { key: 'crawler.ai_robots', flag: 'ai_robots', on: 'requested', off: 'off' },
    { key: 'crawler.ai_403', flag: 'ai_403', on: 'blocked', off: 'notBlocked' },
    { key: 'crawler.ai_xrobots', flag: 'ai_x_robots', on: 'requested', off: 'off' },
  ] },
  { id: 'active', fields: [
    { key: 'crawler.honeypot', flag: 'honeypot', on: 'on', off: 'off' },
    { key: 'crawler.tarpit', flag: 'tarpit', on: 'on', off: 'off' },
  ] },
] as const
const radioName = useId()
const loading = ref(true)
const error = ref('')
const values = ref<Record<string, unknown>>({})
const policy = ref<Policy>('standard')
const writing = ref(false)
const previewLoading = ref(false)
const previewError = ref('')
const previewMismatch = ref(false)
const preview = ref<RobotsPreviewResponse | null>(null)
const robotsOpen = ref(false)
const busy = computed(() => writing.value || previewLoading.value)
const writesBlocked = computed(() => busy.value || previewMismatch.value)
const effective = computed(() => preview.value?.effective ?? null)
const embeddingActive = computed(() => effective.value ? effective.value.ai_robots || effective.value.ai_403 || effective.value.ai_x_robots || effective.value.honeypot : null)
const challengeActive = computed(() => effective.value?.honeypot || effective.value?.tarpit)
let previewSequence = 0
onBeforeUnmount(() => { previewSequence++ })

async function loadPreview() {
  const sequence = ++previewSequence
  preview.value = null
  previewError.value = ''
  previewMismatch.value = false
  previewLoading.value = true
  try {
    const result = await getRobotsPreview()
    if (sequence !== previewSequence) return
    if (result.policy !== policy.value) {
      previewMismatch.value = true
      throw new Error(t('settings.botProtectionSettings.policyChanged'))
    }
    preview.value = result
  } catch (cause) {
    if (sequence === previewSequence) previewError.value = toErrorMessage(cause, t('settings.botProtectionSettings.previewFailed'))
  } finally {
    if (sequence === previewSequence) previewLoading.value = false
  }
}
async function loadSettings() {
  loading.value = true
  error.value = ''
  try {
    const settings = await getInstanceSettings()
    values.value = (settings.values ?? {}) as Record<string, unknown>
    const raw = values.value['crawler.policy']
    policy.value = policies.find(value => value === raw) ?? 'standard'
    await loadPreview()
  } catch (cause) {
    error.value = toErrorMessage(cause, t('settings.botProtectionSettings.loadFailed'))
  } finally {
    loading.value = false
  }
}
onMounted(loadSettings)

// A successful write stays successful even if refreshing the preview fails.
// All related controls remain locked until its effective response is settled.
async function commitSetting(key: string, next: unknown) {
  if (writesBlocked.value) throw new Error(t('settings.botProtectionSettings.waitForSave'))
  writing.value = true
  try {
    await patchInstanceSettings({ [key]: next })
    values.value = { ...values.value, [key]: next }
    if (key === 'crawler.policy') policy.value = next as Policy
    await loadPreview()
  } finally {
    writing.value = false
  }
}
const commitPolicy = (next: unknown) => commitSetting('crawler.policy', next)
const flagCommitters = Object.fromEntries(groups.flatMap(group => group.fields.map(field => [field.key, (next: unknown) => commitSetting(field.key, next)])))
// Lockdown and turning search indexing off can drop the site from search
// results, so both ask first with the warning the page shows once applied.
// Other presets, turning indexing on, and Undo apply at once.
const confirmLockdown = (next: unknown): ConfirmRequest | null => next !== 'lockdown' ? null : {
  title: t('settings.botProtectionSettings.lockdownConfirm.title'),
  message: t('settings.botProtectionSettings.searchWarning'),
  confirmLabel: t('settings.botProtectionSettings.lockdownConfirm.confirm'),
}
const confirmIndexingOff = (next: unknown): ConfirmRequest | null => next !== false ? null : {
  title: t('settings.botProtectionSettings.indexingOffConfirm.title'),
  message: t('settings.botProtectionSettings.searchWarning'),
  confirmLabel: t('settings.botProtectionSettings.indexingOffConfirm.confirm'),
}
function customValue(key: string, flag: keyof Flags): boolean | undefined {
  const stored = values.value[key]
  if (typeof stored === 'boolean') return stored
  // Absent KV values use the server's Custom defaults, never a second table.
  return preview.value?.policy === 'custom' ? preview.value.effective[flag] : undefined
}
function effectLabel(flag: keyof Flags, on: string, off: string) {
  return t(`settings.botProtectionSettings.status.${effective.value ? effective.value[flag] ? on : off : 'unknown'}`)
}
function syncObservationSetting(change: { key: string; value: unknown }) {
  values.value = { ...values.value, [change.key]: change.value }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.botProtectionSettings.loadingSettings')" />
  <div v-else-if="error" role="alert" class="text-sm text-admin-danger space-y-3">
    <p>{{ error }}</p><button type="button" class="btn-secondary" data-testid="settings-retry" @click="loadSettings">{{ t('settings.row.retry') }}</button>
  </div>
  <div v-else class="bot-settings max-w-4xl space-y-5">
    <SectionCard>
      <SettingRow key-name="crawler.policy" :scope="INSTANCE_SCOPE" :initial-value="policy" :disabled="writesBlocked" :commit-fn="commitPolicy" :confirm-when="confirmLockdown" multiline undoable>
        <template #default="{ value, commit, disabled, controlAttrs }">
          <fieldset class="policy-options" v-bind="controlAttrs" :disabled="disabled">
            <label v-for="option in policies" :key="option" class="policy-option" :class="{ selected: value === option }">
              <span class="flex items-center gap-2 text-[13px] font-medium">
                <input type="radio" :name="radioName" :value="option" :checked="value === option" :disabled="disabled" :data-testid="`radio-card-${option}`" @change="commit(option)">
                {{ t(`settings.botProtectionSettings.tiers.${option}.label`) }}
              </span>
              <span class="text-xs text-admin-muted mt-1">{{ t(`settings.botProtectionSettings.tiers.${option}.hint`) }}</span>
            </label>
          </fieldset>
        </template>
      </SettingRow>
      <p class="text-xs text-admin-muted mt-3 mb-5">{{ t(`settings.botProtectionSettings.tiers.${policy}.desc`) }}</p>
      <div v-if="previewLoading" role="status" class="text-xs text-admin-muted py-2">{{ t('settings.botProtectionSettings.loadingEffects') }}</div>
      <div v-else-if="previewError" role="alert" data-testid="effective-error" class="text-sm text-admin-danger py-2">
        <p>{{ t('settings.botProtectionSettings.previewFailed') }} {{ previewError }}</p>
        <button type="button" class="text-admin-accent underline mt-2" data-testid="preview-retry" :disabled="busy" @click="previewMismatch ? loadSettings() : loadPreview()">{{ t('settings.row.retry') }}</button>
      </div>
      <div data-setting-id="bot-protection-flags">
        <section v-for="group in groups" :key="group.id" class="border-t border-admin-border pt-4 mt-3" :data-setting-id="group.id === 'active' ? 'bot-protection-honeypot' : undefined" :aria-labelledby="`${radioName}-${group.id}`">
          <h3 :id="`${radioName}-${group.id}`" class="text-xs font-semibold text-admin-muted mb-3">{{ t(`settings.botProtectionSettings.groups.${group.id}`) }}</h3>
          <p v-if="group.id === 'active' && challengeActive" class="text-xs text-admin-muted mb-3">{{ t('settings.botProtectionSettings.challengeHint') }}</p>
          <template v-for="field in group.fields" :key="field.key">
            <SettingRow :key-name="field.key" :scope="INSTANCE_SCOPE" :initial-value="customValue(field.key, field.flag)" :disabled="writesBlocked || policy !== 'custom' || customValue(field.key, field.flag) === undefined" :commit-fn="flagCommitters[field.key]" :confirm-when="field.flag === 'seo_index' ? confirmIndexingOff : undefined" undoable>
              <template #default="{ value, commit, disabled, controlAttrs }">
                <label v-if="policy === 'custom' && customValue(field.key, field.flag) !== undefined" class="flag-control flex items-center justify-end gap-2 text-xs text-admin-muted min-h-11">
                  <span>{{ t(`settings.botProtectionSettings.status.${value ? 'on' : 'off'}`) }}</span>
                  <ToggleSwitch :model-value="value === true" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit($event)" />
                </label>
                <span v-else class="text-xs whitespace-nowrap" :class="effective?.[field.flag] ? 'text-admin-accent' : 'text-admin-muted'">{{ effectLabel(field.flag, field.on, field.off) }}</span>
              </template>
            </SettingRow>
            <p v-if="field.flag === 'seo_index' && effective?.seo_index === false" class="setting-warning text-xs rounded-md px-3 py-2 mt-1 mb-3">{{ t('settings.botProtectionSettings.searchWarning') }}</p>
            <RouterLink v-if="field.flag === 'honeypot'" :to="{ path: '/admin/logs', query: { category: 'honeypot' } }" class="inline-flex text-xs text-admin-accent underline underline-offset-3 mt-1 mb-3">{{ t('settings.botProtectionSettings.viewActivity') }}</RouterLink>
          </template>
          <p v-if="group.id === 'active' && effective?.tarpit && effective.seo_index && !effective.ai_403 && !effective.honeypot" class="text-xs text-admin-muted pb-2">{{ t('settings.botProtectionSettings.tarpitInactive') }}</p>
        </section>
      </div>
    </SectionCard>
    <CrawlerObservationSettings :initial-values="values" @committed="syncObservationSetting" />
    <section class="space-y-3" :aria-labelledby="`${radioName}-tools`">
      <h2 :id="`${radioName}-tools`" class="text-sm font-semibold">{{ t('settings.botProtectionSettings.tools') }}</h2>
      <DisclosureSection v-model:open="robotsOpen" :title="t('settings.botProtectionSettings.robotsPreview.title')">
        <p class="text-xs text-admin-muted mb-3">{{ t('settings.botProtectionSettings.robotsPreview.hint') }}</p>
        <p v-if="previewLoading" role="status" class="text-sm text-admin-muted">{{ t('settings.botProtectionSettings.robotsPreview.loading') }}</p>
        <p v-else-if="previewError" role="alert" class="text-sm text-admin-danger">{{ t('settings.botProtectionSettings.robotsPreview.unavailable') }}</p>
        <pre v-else class="text-xs font-mono text-admin-muted leading-relaxed whitespace-pre-wrap break-words">{{ preview?.robots_txt }}</pre>
      </DisclosureSection>
      <CanaryVerification :embedding-active="embeddingActive" />
    </section>
  </div>
</template>

<style scoped>
.bot-settings { container-type: inline-size; }
.policy-options { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: .5rem; width: 100%; margin: 0; padding: 0; border: 0; min-width: 0; }
.policy-option { display: flex; flex-direction: column; min-width: 0; padding: .75rem .625rem; border: 1px solid var(--admin-border); border-radius: .4rem; cursor: pointer; }
.policy-option.selected { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
/* Drawn from admin tokens: the platform radio paints a white disc in the dark
   theme, which reads as selected. The state lives in the border width, so it
   survives forced colours too. */
.policy-option input {
  appearance: none; flex-shrink: 0; width: 14px; height: 14px; margin: 0;
  border: 1px solid var(--admin-muted); border-radius: 50%; background: transparent; cursor: inherit;
}
.policy-option input:checked { border: 4px solid var(--admin-accent); background: var(--admin-accent-fg); }
.policy-option input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.policy-options:disabled .policy-option { cursor: not-allowed; opacity: .6; }
.setting-warning { color: var(--admin-warning); background: color-mix(in srgb, var(--admin-warning) 10%, var(--admin-surface)); }
.flag-control { cursor: pointer; }
@container (max-width: 42rem) { .policy-options { grid-template-columns: repeat(3, minmax(0, 1fr)); } }
@container (max-width: 28rem) { .policy-options { grid-template-columns: repeat(2, minmax(0, 1fr)); } .policy-option:last-child { grid-column: 1 / -1; } }
</style>
