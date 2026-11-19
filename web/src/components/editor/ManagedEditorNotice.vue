<script setup lang="ts">
import type { RecoveryOutcome } from '../../editor/visual/recovery'
import { toErrorMessage } from '../../utils/error'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
defineProps<{ message: string; conflict?: boolean; pending?: boolean; retryDisabled?: boolean; discard?: boolean; discardDisabled?: boolean; recovery?: RecoveryOutcome }>()
const emit = defineEmits<{ versions: []; keep: []; retry: []; discard: [] }>()
const { t } = usePostPageI18n()
</script>
<template>
  <div v-if="message" class="editor-notice" role="status">
    <span>{{ message }}</span>
    <button v-if="conflict" @click="emit('versions')">{{ t('notice.versions') }}</button><button v-if="conflict" @click="emit('keep')">{{ t('notice.keep') }}</button>
    <button v-if="pending" :disabled="retryDisabled" @click="emit('retry')">{{ t('notice.retry') }}</button>
    <button v-if="discard" :disabled="discardDisabled" @click="emit('discard')">{{ t('notice.discard') }}</button>
    <details v-if="recovery?.error"><summary>{{ t('notice.storageDetails') }}</summary><p>{{ t('notice.operation', { operation: recovery.operation }) }}</p><p>{{ toErrorMessage(recovery.error) }}</p><p>{{ recovery.saved ? t('notice.storageSaved') : recovery.fallback.saved ? t('notice.storageTabOnly') : t('notice.storageNone') }}</p></details>
  </div>
</template>
