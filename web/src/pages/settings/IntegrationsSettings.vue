<script setup lang="ts">
import { ref } from 'vue'
import { getSettings, updateSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'

const abuseipdbKey = ref('')
const crowdsecUrl = ref('')
const crowdsecKey = ref('')
const geoipPath = ref('')

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  abuseipdbKey.value,
  crowdsecUrl.value,
  crowdsecKey.value,
  geoipPath.value,
])

async function loadSettings() {
  const settings = await getSettings()
  const rs = settings.runtime_settings ?? {}
  abuseipdbKey.value = rs['ip_reputation.abuseipdb_key'] ?? ''
  crowdsecUrl.value = rs['ip_reputation.crowdsec_url'] ?? ''
  crowdsecKey.value = rs['ip_reputation.crowdsec_key'] ?? ''
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)
const { loading } = usePageLoad(loadSettings)

async function saveSettings() {
  await updateSettings({
    abuseipdb_key: abuseipdbKey.value || undefined,
    crowdsec_url: crowdsecUrl.value || undefined,
    crowdsec_key: crowdsecKey.value || undefined,
  })
  takeSnapshot()
}
</script>

<template>
  <div class="space-y-6">
    <!-- AbuseIPDB -->
    <SectionCard title="AbuseIPDB" subtitle="IP abuse confidence scoring. Used by the firewall for reputation-based blocking.">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="abuseipdbKey" variant="emerald" size="xs">Connected</Badge>
        <Badge v-else variant="gray" size="xs">Not configured</Badge>
      </div>
      <FormField label="API Key" hint="Free tier: 1,000 checks/day.">
        <input
          v-model="abuseipdbKey"
          type="password"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
          placeholder="Your AbuseIPDB API key"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-gray-400 mt-1">
        <a href="https://www.abuseipdb.com/account/api" target="_blank" rel="noopener" class="text-indigo-500 hover:underline">Get a free API key</a>
      </div>
    </SectionCard>

    <!-- CrowdSec -->
    <SectionCard title="CrowdSec" subtitle="Community-driven threat intelligence. Used by the firewall for reputation-based blocking.">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="crowdsecKey" variant="emerald" size="xs">Connected</Badge>
        <Badge v-else variant="gray" size="xs">Not configured</Badge>
      </div>
      <div class="space-y-3">
        <FormField label="API URL" hint="Your CrowdSec Local API endpoint.">
          <input
            v-model="crowdsecUrl"
            type="text"
            class="mt-1 w-full px-3 py-1.5 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
            placeholder="https://your-crowdsec.example.com/v1"
            autocomplete="off"
          >
        </FormField>
        <FormField label="Bouncer Key">
          <input
            v-model="crowdsecKey"
            type="password"
            class="mt-1 w-full px-3 py-1.5 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
            placeholder="Your CrowdSec bouncer key"
            autocomplete="off"
          >
        </FormField>
      </div>
    </SectionCard>

    <!-- GeoIP Database -->
    <SectionCard title="GeoIP Database" subtitle="Country-level IP geolocation. Used by the firewall for country-based filtering.">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="geoipPath" variant="emerald" size="xs">Loaded</Badge>
        <Badge v-else variant="gray" size="xs">Not configured</Badge>
      </div>
      <FormField label="MMDB File Path" hint="Path to a MaxMind-format database file (e.g. DB-IP Lite).">
        <input
          v-model="geoipPath"
          type="text"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
          placeholder="/path/to/dbip-country-lite.mmdb"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-gray-400 mt-1">
        <a href="https://db-ip.com/db/lite.php" target="_blank" rel="noopener" class="text-indigo-500 hover:underline">Download DB-IP Lite</a>
        (free, CC-BY-4.0)
      </div>
    </SectionCard>
  </div>
</template>
