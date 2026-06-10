<script setup lang="ts">
import { ref } from 'vue'
import { getSettings, updateSettings } from '@/api/client'
import type { UpdateSettings } from '@/api/types'

// getipintel_email is pending addition to UpdateSettings — extend locally.
type IntegrationsSettings = UpdateSettings & { getipintel_email?: string }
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
  const payload: IntegrationsSettings = {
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
    <SectionCard title="AbuseIPDB" subtitle="IP abuse confidence scoring. Used by the firewall for reputation-based blocking.">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="abuseipdbKey" variant="emerald" size="xs">Connected</Badge>
        <Badge v-else variant="gray" size="xs">Not configured</Badge>
      </div>
      <FormField label="API Key" hint="Free tier: 1,000 checks/day.">
        <input
          v-model="abuseipdbKey"
          type="password"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          placeholder="Your AbuseIPDB API key"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://www.abuseipdb.com/account/api" target="_blank" rel="noopener" class="text-admin-accent hover:underline">Get a free API key</a>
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
            class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
            placeholder="https://your-crowdsec.example.com/v1"
            autocomplete="off"
          >
        </FormField>
        <FormField label="Bouncer Key">
          <input
            v-model="crowdsecKey"
            type="password"
            class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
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
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          placeholder="/path/to/dbip-country-lite.mmdb"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://db-ip.com/db/lite.php" target="_blank" rel="noopener" class="text-admin-accent hover:underline">Download DB-IP Lite</a>
        (free, CC-BY-4.0)
      </div>
    </SectionCard>

    <!-- GetIPIntel -->
    <SectionCard title="GetIPIntel" subtitle="Free ML-based proxy/VPN detection. No API key needed, just a contact email.">
      <div class="flex items-center gap-2 mb-3">
        <Badge v-if="getipintelEmail" variant="emerald" size="xs">Connected</Badge>
        <Badge v-else variant="gray" size="xs">Not configured</Badge>
      </div>
      <FormField label="Contact Email" hint="Required for rate limiting. Free tier: 15 requests/minute.">
        <input
          v-model="getipintelEmail"
          type="email"
          class="mt-1 w-full px-3 py-1.5 text-sm border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
          placeholder="admin@example.com"
          autocomplete="off"
        >
      </FormField>
      <div class="text-[10px] text-admin-muted mt-1">
        <a href="https://getipintel.net/" target="_blank" rel="noopener" class="text-admin-accent hover:underline">getipintel.net</a>
        — returns probability (0-1) that an IP is a proxy/VPN
      </div>
    </SectionCard>
  </div>
</template>
