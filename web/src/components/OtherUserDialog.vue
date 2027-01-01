<script setup lang="ts">
import { computed } from 'vue'
import { useAuth } from '@/composables/useAuth'
import { useOtherUser } from '@/composables/useOtherUser'
import { useOtherUserI18n } from '@/composables/useOtherUserI18n'
import ManagedEditorDialog from './editor/ManagedEditorDialog.vue'
import SignedInAccounts from './editor/SignedInAccounts.vue'

/** The window over a page whose user is no longer the one signed in. Open while mounted. */
const { t } = useOtherUserI18n()
const { user } = useAuth()
const { signedInNow, changesNotSaved, closeWindow, signIn, continueAsSignedIn } = useOtherUser()

const other = computed(() => typeof signedInNow.value === 'object' ? signedInNow.value : null)
const expected = computed(() => ({ name: user.value?.display_name || user.value?.username || '', username: user.value?.username ?? '' }))
</script>

<template>
  <ManagedEditorDialog class="other-user-dialog" :title="t(signedInNow === 'nobody' ? 'nobody' : 'otherUser')" data-testid="other-user-dialog" @close="closeWindow">
    <SignedInAccounts :now="other" :expected="expected" />
    <p v-if="changesNotSaved" class="other-user-note">{{ t('changesNotSaved') }}</p>
    <div class="modal-actions">
      <button type="button" @click="closeWindow">{{ t('close') }}</button>
      <span class="other-user-gap"></span>
      <button v-if="other" type="button" class="other-user-continue" @click="continueAsSignedIn">{{ t('continueAs', { name: other.name }) }}</button>
      <button type="button" class="primary" @click="signIn">{{ t('signIn') }}</button>
    </div>
  </ManagedEditorDialog>
</template>

<style>
.managed-dialog.other-user-dialog { max-width: 520px; padding: 22px 24px 20px; border-top: 3px solid var(--admin-danger); background: var(--admin-bg); }
.other-user-dialog .dialog-heading { margin-bottom: 16px; }
.other-user-dialog .other-user-note { margin: 14px 0 0; }
.managed-dialog.other-user-dialog .modal-actions { margin-top: 18px; padding-top: 0; border-top: 0; }
.other-user-dialog .modal-actions button:not(.primary) { background: var(--admin-surface); }
.other-user-gap { flex: 1; }
.other-user-continue { min-width: 0; max-width: 100%; overflow-wrap: anywhere; }
@media (max-width: 700px) {
  .managed-dialog.other-user-dialog { padding: 18px 16px 16px; }
  .other-user-gap { display: none; }
  .managed-dialog.other-user-dialog .modal-actions button { flex: 1 1 100%; }
  .other-user-dialog .modal-actions .primary { order: -2; }
  .other-user-dialog .modal-actions .other-user-continue { order: -1; }
}
</style>
