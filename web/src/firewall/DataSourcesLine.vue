<script setup lang="ts">
// The reputation providers' line on the Firewall's Dashboard and Automated
// tabs: each provider's state and a link to Integrations, where their keys
// are set.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ProviderStatus } from '@/api/types'

const props = defineProps<{
  secretsSet: Record<string, boolean>
  crowdsecUrl: string
  /** Live provider states from the firewall status; undefined until it loads or when it could not be read. */
  providers?: readonly ProviderStatus[]
}>()

const { t } = useI18n()

/**
 * Configured is not the same as answering, and this line is where the
 * difference belongs: the reputation layer says whether it is enforcing at
 * all, while this names which provider is holding back and why. "Call
 * allowance spent" and "Paused" call for different responses from an admin
 * (a bigger plan against a look at the logs), so they must not both read as
 * "Connected".
 *
 * An unknown live state (status not loaded, not readable, or no checker
 * built) falls back to "Connected", as this read before there was any live
 * state to consult.
 */
function sourceStatus(configured: boolean, provider: string): string {
  if (!configured) return t('pages.firewallPage.notConfigured')
  switch (props.providers?.find(p => p.name === provider)?.state) {
    case 'quota-spent': return t('pages.firewallPage.quotaSpent')
    case 'paused': return t('pages.firewallPage.providerPaused')
    default: return t('pages.firewallPage.connected')
  }
}

const text = computed(() => t('pages.firewallPage.dataSources', {
  abuseipdb: sourceStatus(!!props.secretsSet['security.abuseipdb_key'], 'abuseipdb'),
  crowdsec: sourceStatus(props.crowdsecUrl !== '' && (props.secretsSet['security.crowdsec_key'] ?? false), 'crowdsec'),
  getipintel: sourceStatus(!!props.secretsSet['security.getipintel_email'], 'getipintel'),
}))
</script>

<template>
  <p class="text-xs text-admin-muted leading-relaxed px-1" data-testid="fw-sources">
    {{ text }}
    <RouterLink to="/admin/settings/integrations" class="text-admin-accent hover:underline">{{ t('kanri.shell.nav.views.integrations') }}</RouterLink>
  </p>
</template>
