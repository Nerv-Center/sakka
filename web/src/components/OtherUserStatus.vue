<script setup lang="ts">
import { useOtherUser } from '@/composables/useOtherUser'
import { useOtherUserI18n } from '@/composables/useOtherUserI18n'

/** In a page's head once the window about the other user is closed: why nothing can be saved, and the way back. */
const { t } = useOtherUserI18n()
const { signedInNow, signIn } = useOtherUser()
</script>

<template>
  <div class="other-user-status" data-testid="other-user-status">
    <span role="status">{{ t(signedInNow === 'nobody' ? 'nobodyShort' : 'otherUserShort') }}</span>
    <button type="button" class="btn-primary" @click="signIn">{{ t('signIn') }}</button>
  </div>
</template>

<style scoped>
.other-user-status { display: flex; flex-shrink: 0; align-items: center; gap: 12px; color: var(--admin-danger-text); font-size: 13px; }
.other-user-status > button { flex-shrink: 0; }
</style>
