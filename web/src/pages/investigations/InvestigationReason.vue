<script setup lang="ts">
import { useInvestigationI18n } from './i18n'
defineProps<{ reason: string }>()
const { t } = useInvestigationI18n()
</script>
<template><details v-if="reason.length > 180" class="inv-reason"><summary>{{ t('reason') }}</summary><p>{{ reason }}</p></details><p v-else class="inv-reason">{{ reason }}</p></template>
