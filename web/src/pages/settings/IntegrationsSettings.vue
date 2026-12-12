<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings, putInstanceSecret, deleteInstanceSecret } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SecretInput from '@/components/ui/SecretInput.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const { t } = useI18n()
const error = ref('')
const values = ref<Record<string, unknown>>({})
const secretsSet = ref<Record<string, boolean>>({})
const secretLoading = ref<Record<string, boolean>>({})
const secretErrors = ref<Record<string, string>>({})
// Free-tier limits the server applies while a quota is unset (the mamori
// crate's ABUSEIPDB_DEFAULT_DAILY_QUOTA and GETIPINTEL_DEFAULT_MINUTE_QUOTA).
const ABUSEIPDB_DEFAULT_DAILY_QUOTA = 1000
const GETIPINTEL_DEFAULT_MINUTE_QUOTA = 15
const providers = [
  { id: 'abuseipdb', name: 'AbuseIPDB', key: 'security.abuseipdb_key', quota: 'security.abuseipdb_daily_quota', quotaDefault: ABUSEIPDB_DEFAULT_DAILY_QUOTA, placeholder: 'apiKeyPlaceholder' },
  { id: 'crowdsec', name: 'CrowdSec', key: 'security.crowdsec_key', placeholder: 'bouncerKeyPlaceholder' },
  { id: 'getipintel', name: 'GetIPIntel', key: 'security.getipintel_email', quota: 'security.getipintel_minute_quota', quotaDefault: GETIPINTEL_DEFAULT_MINUTE_QUOTA, placeholder: 'emailPlaceholder' },
]
const { loading } = usePageLoad(async () => {
  const result = await getInstanceSettings()
  values.value = (result.values ?? {}) as Record<string, unknown>
  secretsSet.value = result.secrets_set ?? {}
}, error)

async function saveSecret(key: string, value: string) {
  if (secretLoading.value[key]) return
  secretLoading.value[key] = true
  secretErrors.value[key] = ''
  try {
    const result = await putInstanceSecret(key, value)
    secretsSet.value[key] = result.secrets_set?.[key] ?? true
  } catch (e) {
    secretErrors.value[key] = toErrorMessage(e, t('settings.row.couldNotSave'))
  } finally { secretLoading.value[key] = false }
}

const clearAction = useConfirmAction<{ key: string; label: string }>()
function requestClear(key: string) {
  if (!secretLoading.value[key]) clearAction.request({ key, label: t(`settings.fields.${key}.label`) })
}
async function executeClear() {
  try {
    await clearAction.execute(async ({ key }) => {
      secretLoading.value[key] = true
      secretErrors.value[key] = ''
      try {
        const result = await deleteInstanceSecret(key)
        secretsSet.value[key] = result.secrets_set?.[key] ?? false
      } catch (e) {
        secretErrors.value[key] = toErrorMessage(e, t('settings.row.couldNotSave'))
        throw e
      } finally { secretLoading.value[key] = false }
    })
  } catch { /* The row shows the error; the confirmation remains open to retry. */ }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" />
  <div v-else class="max-w-3xl space-y-5">
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <SectionCard v-for="provider in providers" :key="provider.id" :data-setting-id="provider.id" :title="provider.name">
      <SettingRow v-if="provider.id === 'crowdsec'" key-name="security.crowdsec_url" :scope="INSTANCE_SCOPE" :initial-value="values['security.crowdsec_url'] ?? ''" format="mono" />
      <SettingRow :key-name="provider.key" :scope="INSTANCE_SCOPE" :initial-value="undefined" :secret-set="secretsSet[provider.key] ?? false">
        <template #default="{ controlAttrs }">
          <div class="w-80 max-w-full">
            <SecretInput
              inline v-bind="controlAttrs" :label="t(`settings.fields.${provider.key}.label`)"
              :is-set="secretsSet[provider.key] ?? false" :loading="secretLoading[provider.key] ?? false"
              :placeholder="t(`settings.integrationsSettings.${provider.id}.${provider.placeholder}`)"
              :aria-invalid="secretErrors[provider.key] ? 'true' : undefined"
              @set="saveSecret(provider.key, $event)" @clear="requestClear(provider.key)"
            />
            <p v-if="secretErrors[provider.key]" role="alert" class="text-xs text-admin-danger-text mt-1">{{ secretErrors[provider.key] }}</p>
          </div>
        </template>
      </SettingRow>
      <SettingRow v-if="provider.quota" :key-name="provider.quota" :scope="INSTANCE_SCOPE" :initial-value="values[provider.quota]" :numeric-placeholder="provider.quotaDefault" />
      <a v-if="provider.id === 'abuseipdb'" href="https://www.abuseipdb.com/account/api" target="_blank" rel="noopener" class="text-xs text-admin-accent hover:underline">{{ t('settings.integrationsSettings.abuseipdb.getFreeKey') }}</a>
      <a v-if="provider.id === 'getipintel'" href="https://getipintel.net/" target="_blank" rel="noopener" class="text-xs text-admin-accent hover:underline">getipintel.net</a>
    </SectionCard>
    <SectionCard title="GeoIP">
      <SettingRow key-name="geoip.mmdb_path" :scope="INSTANCE_SCOPE" :initial-value="values['geoip.mmdb_path'] ?? ''" format="mono" :placeholder="t('settings.integrationsSettings.geoip.mmdbPathPlaceholder')" />
      <a href="https://db-ip.com/db/lite.php" target="_blank" rel="noopener" class="text-xs text-admin-accent hover:underline">{{ t('settings.integrationsSettings.geoip.downloadLink') }}</a>
      <RouterLink to="/admin/firewall/automated" class="text-xs text-admin-accent hover:underline block mt-2">{{ t('settings.integrationsSettings.geoip.manageCountries') }}</RouterLink>
    </SectionCard>
  </div>
  <ConfirmModal
    v-if="clearAction.pending.value" :title="t('settings.integrationsSettings.clearConfirm.title')"
    :message="t('settings.integrationsSettings.clearConfirm.message', { label: clearAction.pending.value.label })"
    :confirm-label="t('settings.integrationsSettings.clearConfirm.confirm')" variant="danger"
    :loading="clearAction.loading.value" @confirm="executeClear" @cancel="clearAction.cancel()"
  />
</template>
