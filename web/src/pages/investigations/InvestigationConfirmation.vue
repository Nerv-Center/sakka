<script setup lang="ts">
import BaseModal from '@/components/ui/BaseModal.vue'
import type { PreparedInvestigation } from '@/api/investigations'
import { useInvestigationI18n } from './i18n'
import { formatTime } from './presentation'
defineProps<{ prepared: PreparedInvestigation; reason: string; pending: boolean }>()
defineEmits<{ confirm: []; cancel: [] }>()
const { t, locale } = useInvestigationI18n()
</script>

<template>
  <BaseModal :title="t('confirmTitle')" width="600px" initial-focus="[data-cancel-access]" :dismissible="!pending" @close="$emit('cancel')">
    <div class="investigation-dialog">
      <p>{{ t('confirmIntro') }}</p>
      <dl class="inv-details inv-summary"><div><dt>{{ t('url') }}</dt><dd class="inv-reference">{{ prepared.canonical_reference }}</dd></div><div><dt>{{ t('reason') }}</dt><dd>{{ reason }}</dd></div></dl>
      <dl class="inv-details"><div><dt>{{ t('scope') }}</dt><dd>{{ prepared.reference.kind === 'post' ? t('postScope') : t('fileScope') }}</dd></div><div><dt>{{ t('access') }}</dt><dd>{{ t('readOnly') }}</dd></div><div><dt>{{ t('expires') }}</dt><dd>{{ formatTime(prepared.expires_at, locale) }}</dd></div></dl>
      <p class="inv-muted">{{ t('ownerNotice') }}</p>
    </div>
    <template #footer><button data-cancel-access class="inv-button" :disabled="pending" @click="$emit('cancel')">{{ t('cancel') }}</button><button data-confirm-access class="inv-button inv-primary" :disabled="pending" @click="$emit('confirm')">{{ pending ? t('opening') : t('confirm') }}</button></template>
  </BaseModal>
</template>
