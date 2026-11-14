<script setup lang="ts">
import type { RecoveryOutcome } from '../../editor/visual/recovery'
import { toErrorMessage } from '../../utils/error'
defineProps<{ message: string; conflict?: boolean; pending?: boolean; retryDisabled?: boolean; recovery?: RecoveryOutcome }>()
const emit = defineEmits<{ versions: []; keep: []; retry: [] }>()
</script>
<template>
  <div v-if="message" class="editor-notice" role="status">
    <span>{{ message }}</span>
    <button v-if="conflict" @click="emit('versions')">Versions</button><button v-if="conflict" @click="emit('keep')">Keep my changes</button>
    <button v-if="pending" :disabled="retryDisabled" @click="emit('retry')">Retry</button>
    <details v-if="recovery?.error"><summary>Storage details</summary><p>Operation: {{ recovery.operation }}</p><p>{{ toErrorMessage(recovery.error) }}</p><p>{{ recovery.saved ? 'Saved on this device.' : recovery.fallback.saved ? 'Available only in this tab.' : 'Not saved.' }}</p></details>
  </div>
</template>
