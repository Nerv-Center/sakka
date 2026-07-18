<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, updateSettings, getInstanceSettings, putInstanceSecret, deleteInstanceSecret } from '@/api/client'
import type { UpdateSettings } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { toErrorMessage } from '@/utils/error'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'
import SecretInput from '@/components/ui/SecretInput.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'

const { t } = useI18n()

const error = ref('')

// Non-secret fields only — these still ride the footer PATCH via the legacy
// updateSettings() adapter.
const crowdsecUrl = ref('')
const geoipPath = ref('')
// Comma-separated ISO 3166-1 alpha-2 lists (geoip.blocked_countries /
// geoip.allowed_countries) — stored and transmitted as CSV strings, matching
// the backend's `load_csv` read path (engine/src/serve.rs) and
// IpReputationConfig's Vec<String> parsing (sakka-security::ip_reputation).
const geoipBlockedCountries = ref('')
const geoipAllowedCountries = ref('')

// Secret fields are write-only actions now (immediate PUT/DELETE), not form
// state: `secrets_set` is the only signal the backend ever gives back about
// them. Never populated from `runtime_settings`, which has always filtered
// secrets out — that's what left the old "Connected" badges permanently
// broken after a reload.
const secretsSet = ref<Record<string, boolean>>({})
const secretLoading = ref<Record<string, boolean>>({})

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  crowdsecUrl.value,
  geoipPath.value,
  geoipBlockedCountries.value,
  geoipAllowedCountries.value,
])

async function loadSettings() {
  const [settings, instance] = await Promise.all([getSettings(), getInstanceSettings()])
  const rs = settings.runtime_settings ?? {}
  crowdsecUrl.value = rs['security.crowdsec_url'] ?? ''
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  geoipBlockedCountries.value = rs['geoip.blocked_countries'] ?? ''
  geoipAllowedCountries.value = rs['geoip.allowed_countries'] ?? ''
  secretsSet.value = instance.secrets_set ?? {}
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)
usePageLoad(loadSettings)

async function saveSettings() {
  const payload: UpdateSettings = {
    crowdsec_url: crowdsecUrl.value || undefined,
    geoip_path: geoipPath.value || undefined,
    geoip_blocked_countries: geoipBlockedCountries.value || undefined,
    geoip_allowed_countries: geoipAllowedCountries.value || undefined,
  }
  await updateSettings(payload)
  takeSnapshot()
}

async function saveSecret(key: string, value: string) {
  secretLoading.value[key] = true
  try {
    const result = await putInstanceSecret(key, value)
    secretsSet.value = result.secrets_set ?? {}
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save credential')
  } finally {
    secretLoading.value[key] = false
  }
}

const clearAction = useConfirmAction<{ key: string; label: string }>()

function requestClear(key: string, label: string) {
  clearAction.request({ key, label })
}

async function executeClear() {
  await clearAction.execute(async ({ key }) => {
    secretLoading.value[key] = true
    try {
      const result = await deleteInstanceSecret(key)
      secretsSet.value = result.secrets_set ?? {}
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to clear credential')
      throw e
    } finally {
      secretLoading.value[key] = false
    }
  })
}
</script>

<template>
  <div class="space-y-6">
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

    <!-- AbuseIPDB -->
    <SectionCard data-setting-id="abuseipdb" title="AbuseIPDB" :subtitle="t('settings.integrationsSettings.abuseipdb.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="secretsSet['security.abuseipdb_key']" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <SecretInput
        :label="t('settings.integrationsSettings.abuseipdb.apiKeyLabel')"
        :hint="t('settings.integrationsSettings.abuseipdb.apiKeyHint')"
        :is-set="secretsSet['security.abuseipdb_key'] ?? false"
        :loading="secretLoading['security.abuseipdb_key'] ?? false"
        :placeholder="t('settings.integrationsSettings.abuseipdb.apiKeyPlaceholder')"
        @set="saveSecret('security.abuseipdb_key', $event)"
        @clear="requestClear('security.abuseipdb_key', t('settings.integrationsSettings.abuseipdb.apiKeyLabel'))"
      />
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://www.abuseipdb.com/account/api" target="_blank" rel="noopener" class="text-admin-accent hover:underline">{{ t('settings.integrationsSettings.abuseipdb.getFreeKey') }}</a>
      </div>
    </SectionCard>

    <!-- CrowdSec -->
    <SectionCard data-setting-id="crowdsec" title="CrowdSec" :subtitle="t('settings.integrationsSettings.crowdsec.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="secretsSet['security.crowdsec_key']" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <div class="space-y-3">
        <FormField :label="t('settings.integrationsSettings.crowdsec.apiUrlLabel')" :hint="t('settings.integrationsSettings.crowdsec.apiUrlHint')">
          <input
            v-model="crowdsecUrl"
            type="text"
            class="input-base mt-1"
            data-testid="crowdsec-url"
            :placeholder="t('settings.integrationsSettings.crowdsec.apiUrlPlaceholder')"
            autocomplete="off"
          >
        </FormField>
        <SecretInput
          :label="t('settings.integrationsSettings.crowdsec.bouncerKeyLabel')"
          :is-set="secretsSet['security.crowdsec_key'] ?? false"
          :loading="secretLoading['security.crowdsec_key'] ?? false"
          :placeholder="t('settings.integrationsSettings.crowdsec.bouncerKeyPlaceholder')"
          @set="saveSecret('security.crowdsec_key', $event)"
          @clear="requestClear('security.crowdsec_key', t('settings.integrationsSettings.crowdsec.bouncerKeyLabel'))"
        />
      </div>
    </SectionCard>

    <!-- GeoIP Database -->
    <SectionCard title="GeoIP Database" :subtitle="t('settings.integrationsSettings.geoip.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="geoipPath" variant="emerald" size="xs">{{ t('settings.integrationsSettings.geoip.loaded') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <FormField data-setting-id="geoip-path" :label="t('settings.integrationsSettings.geoip.mmdbPathLabel')" :hint="t('settings.integrationsSettings.geoip.mmdbPathHint')">
        <input
          v-model="geoipPath"
          type="text"
          class="input-base mt-1"
          data-testid="geoip-mmdb-path"
          :placeholder="t('settings.integrationsSettings.geoip.mmdbPathPlaceholder')"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://db-ip.com/db/lite.php" target="_blank" rel="noopener" class="text-admin-accent hover:underline">{{ t('settings.integrationsSettings.geoip.downloadLink') }}</a>
        {{ t('settings.integrationsSettings.geoip.downloadNote') }}
      </div>

      <div class="mt-3 pt-3 border-t border-admin-border space-y-3" data-setting-id="geoip-countries">
        <FormField :label="t('settings.integrationsSettings.geoip.blockedCountriesLabel')" :hint="t('settings.integrationsSettings.geoip.blockedCountriesHint')">
          <input
            v-model="geoipBlockedCountries"
            type="text"
            class="input-base mt-1 font-mono"
            data-testid="geoip-blocked-countries"
            :placeholder="t('settings.integrationsSettings.geoip.blockedCountriesPlaceholder')"
            autocomplete="off"
          >
        </FormField>
        <FormField :label="t('settings.integrationsSettings.geoip.allowedCountriesLabel')" :hint="t('settings.integrationsSettings.geoip.allowedCountriesHint')">
          <input
            v-model="geoipAllowedCountries"
            type="text"
            class="input-base mt-1 font-mono"
            data-testid="geoip-allowed-countries"
            :placeholder="t('settings.integrationsSettings.geoip.allowedCountriesPlaceholder')"
            autocomplete="off"
          >
        </FormField>
      </div>
    </SectionCard>

    <!-- GetIPIntel -->
    <SectionCard data-setting-id="getipintel" title="GetIPIntel" :subtitle="t('settings.integrationsSettings.getipintel.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="secretsSet['security.getipintel_email']" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <SecretInput
        :label="t('settings.integrationsSettings.getipintel.emailLabel')"
        :hint="t('settings.integrationsSettings.getipintel.emailHint')"
        :is-set="secretsSet['security.getipintel_email'] ?? false"
        :loading="secretLoading['security.getipintel_email'] ?? false"
        :placeholder="t('settings.integrationsSettings.getipintel.emailPlaceholder')"
        @set="saveSecret('security.getipintel_email', $event)"
        @clear="requestClear('security.getipintel_email', t('settings.integrationsSettings.getipintel.emailLabel'))"
      />
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://getipintel.net/" target="_blank" rel="noopener" class="text-admin-accent hover:underline">getipintel.net</a>
        {{ t('settings.integrationsSettings.getipintel.description') }}
      </div>
    </SectionCard>
  </div>

  <ConfirmModal
    v-if="clearAction.pending.value"
    :title="t('settings.integrationsSettings.clearConfirm.title')"
    :message="t('settings.integrationsSettings.clearConfirm.message', { label: clearAction.pending.value.label })"
    :confirm-label="t('settings.integrationsSettings.clearConfirm.confirm')"
    :loading="clearAction.loading.value"
    variant="danger"
    @confirm="executeClear"
    @cancel="clearAction.cancel"
  />
</template>
