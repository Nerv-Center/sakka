<script setup lang="ts">
import type { InvestigationRecord } from '@/api/investigations'
import { formatTime, formatEnd } from './presentation'
import { useInvestigationI18n } from './i18n'
defineProps<{ grant: InvestigationRecord }>()
const { t, locale } = useInvestigationI18n()
</script>
<template>
  <dl class="inv-details">
    <div><dt>{{ t('url') }}</dt><dd class="inv-reference">{{ grant.canonical_reference }}</dd></div>
    <div><dt>{{ t('reason') }}</dt><dd>{{ grant.reason }}</dd></div>
    <div><dt>{{ t('grant') }}</dt><dd class="inv-reference">{{ grant.id }}</dd></div>
    <div><dt>{{ t('investigator') }}</dt><dd>{{ grant.actor_name }}</dd></div>
    <div><dt>{{ t('started') }}</dt><dd>{{ formatTime(grant.created_at, locale) }}</dd></div>
    <div><dt>{{ t('expires') }}</dt><dd>{{ formatTime(grant.expires_at, locale) }}</dd></div>
    <div v-if="grant.status !== 'active'"><dt>{{ t('ended') }}</dt><dd>{{ formatEnd(grant, locale) }}</dd></div>
    <div><dt>{{ t('views') }}</dt><dd>{{ grant.views }}</dd></div>
  </dl>
</template>
