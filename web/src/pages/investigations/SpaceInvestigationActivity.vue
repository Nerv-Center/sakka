<script setup lang="ts">
import InvestigationHistory from './InvestigationHistory.vue'
import { useInvestigationI18n } from './i18n'
import './investigations.css'
defineProps<{ space: string }>()
const { t } = useInvestigationI18n()
</script>
<template><div class="investigations-page"><InvestigationHistory :space="space"><template #heading="{ refresh, loading }"><header class="inv-heading"><div><h1>{{ t('activityTitle') }}</h1><p class="inv-muted">{{ t('activitySubtitle') }}</p></div><button class="inv-button" :disabled="loading" @click="refresh">{{ t('refresh') }}</button></header></template></InvestigationHistory></div></template>
