<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, updateSettings } from '@/api/client'
import type { UpdateSettings } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'

const { t } = useI18n()

const abuseipdbKey = ref('')
const crowdsecUrl = ref('')
const crowdsecKey = ref('')
const geoipPath = ref('')
const getipintelEmail = ref('')

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  abuseipdbKey.value,
  crowdsecUrl.value,
  crowdsecKey.value,
  geoipPath.value,
  getipintelEmail.value,
])

async function loadSettings() {
  const settings = await getSettings()
  const rs = settings.runtime_settings ?? {}
  abuseipdbKey.value = rs['ip_reputation.abuseipdb_key'] ?? ''
  crowdsecUrl.value = rs['ip_reputation.crowdsec_url'] ?? ''
  crowdsecKey.value = rs['ip_reputation.crowdsec_key'] ?? ''
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  getipintelEmail.value = rs['security.getipintel_email'] ?? ''
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)
const { loading } = usePageLoad(loadSettings)

async function saveSettings() {
  const payload: UpdateSettings = {
    abuseipdb_key: abuseipdbKey.value || undefined,
    crowdsec_url: crowdsecUrl.value || undefined,
    crowdsec_key: crowdsecKey.value || undefined,
    getipintel_email: getipintelEmail.value || undefined,
  }
  await updateSettings(payload)
  takeSnapshot()
}
</script>

<template>
  <div class="space-y-6">
    <!-- AbuseIPDB -->
    <SectionCard title="AbuseIPDB" :subtitle="t('settings.integrationsSettings.abuseipdb.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="abuseipdbKey" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <FormField :label="t('settings.integrationsSettings.abuseipdb.apiKeyLabel')" :hint="t('settings.integrationsSettings.abuseipdb.apiKeyHint')">
        <input
          v-model="abuseipdbKey"
          type="password"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          :placeholder="t('settings.integrationsSettings.abuseipdb.apiKeyPlaceholder')"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://www.abuseipdb.com/account/api" target="_blank" rel="noopener" class="text-admin-accent hover:underline">{{ t('settings.integrationsSettings.abuseipdb.getFreeKey') }}</a>
      </div>
    </SectionCard>

    <!-- CrowdSec -->
    <SectionCard title="CrowdSec" :subtitle="t('settings.integrationsSettings.crowdsec.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="crowdsecKey" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <div class="space-y-3">
        <FormField :label="t('settings.integrationsSettings.crowdsec.apiUrlLabel')" :hint="t('settings.integrationsSettings.crowdsec.apiUrlHint')">
          <input
            v-model="crowdsecUrl"
            type="text"
            class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
            :placeholder="t('settings.integrationsSettings.crowdsec.apiUrlPlaceholder')"
            autocomplete="off"
          >
        </FormField>
        <FormField :label="t('settings.integrationsSettings.crowdsec.bouncerKeyLabel')">
          <input
            v-model="crowdsecKey"
            type="password"
            class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
            :placeholder="t('settings.integrationsSettings.crowdsec.bouncerKeyPlaceholder')"
            autocomplete="off"
          >
        </FormField>
      </div>
    </SectionCard>

    <!-- GeoIP Database -->
    <SectionCard title="GeoIP Database" :subtitle="t('settings.integrationsSettings.geoip.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="geoipPath" variant="emerald" size="xs">{{ t('settings.integrationsSettings.geoip.loaded') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <FormField :label="t('settings.integrationsSettings.geoip.mmdbPathLabel')" :hint="t('settings.integrationsSettings.geoip.mmdbPathHint')">
        <input
          v-model="geoipPath"
          type="text"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          :placeholder="t('settings.integrationsSettings.geoip.mmdbPathPlaceholder')"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://db-ip.com/db/lite.php" target="_blank" rel="noopener" class="text-admin-accent hover:underline">{{ t('settings.integrationsSettings.geoip.downloadLink') }}</a>
        {{ t('settings.integrationsSettings.geoip.downloadNote') }}
      </div>
    </SectionCard>

    <!-- GetIPIntel -->
    <SectionCard title="GetIPIntel" :subtitle="t('settings.integrationsSettings.getipintel.subtitle')">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="getipintelEmail" variant="emerald" size="xs">{{ t('settings.integrationsSettings.connected') }}</Badge>
        <Badge v-else variant="gray" size="xs">{{ t('settings.integrationsSettings.notConfigured') }}</Badge>
      </div>
      <FormField :label="t('settings.integrationsSettings.getipintel.emailLabel')" :hint="t('settings.integrationsSettings.getipintel.emailHint')">
        <input
          v-model="getipintelEmail"
          type="email"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          :placeholder="t('settings.integrationsSettings.getipintel.emailPlaceholder')"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://getipintel.net/" target="_blank" rel="noopener" class="text-admin-accent hover:underline">getipintel.net</a>
        {{ t('settings.integrationsSettings.getipintel.description') }}
      </div>
    </SectionCard>
  </div>
</template>
