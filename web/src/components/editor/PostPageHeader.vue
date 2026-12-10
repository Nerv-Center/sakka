<script setup lang="ts">
import { computed } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import type { SaveState } from '../../composables/visual-post/header-state'
import type { PostStatus } from '../../api/generated'
import PostStatusPill from '../content/PostStatusPill.vue'
import ReasonButton from './ReasonButton.vue'

/**
 * `status` is left out for a post that was never saved; `statusBusy` disables the status popover's actions.
 * `opensSignedOutDialog`: signed out, the page has a dialog that says more, so the header shows a short state that opens it.
 * `saveReason` and `publishReason` say why Save draft and the publish button do nothing right now (empty when they work);
 * they show as a tooltip. `unavailable` turns both off with no reason, for a page whose post has not loaded.
 * Signed out turns them off with no reason too, since the header already says so.
 */
const props = defineProps<{ spaceName: string; saveState: SaveState; primaryLabel: 'publish_now' | 'publish_changes'; saveReason?: string; publishReason?: string; unavailable?: boolean; status?: PostStatus | null; statusBusy?: boolean
  opensSignedOutDialog?: boolean }>()
const emit = defineEmits<{ save: []; retry: []; signIn: []; publish: []; viewChanges: []; discardChanges: []; showSignedOut: [] }>()
const { t } = usePostPageI18n()
const statusKeys = { not_saved: 'status.notSaved', saving: 'status.saving', saved: 'status.saved', failed: 'status.failed', signed_out: 'status.signedOut', user_changed: 'status.userChanged' } as const
const shortKeys = { signed_out: 'status.signedOutShort', user_changed: 'status.userChanged' } as const
const signedOut = computed(() => props.saveState === 'signed_out' || props.saveState === 'user_changed')
const unusable = computed(() => signedOut.value || !!props.unavailable)
const failing = computed(() => props.saveState === 'failed' || signedOut.value)
/** Save draft and Retry are one button, so keyboard focus stays on it when the label changes. */
const failed = computed(() => props.saveState === 'failed')
const statusText = computed(() => props.saveState === 'none' ? '' : t(statusKeys[props.saveState]))
const shortText = computed(() => props.saveState === 'signed_out' || props.saveState === 'user_changed' ? t(shortKeys[props.saveState]) : '')
</script>

<template>
  <header class="document-header">
    <div class="document-path"><span>{{ t('header.blog') }}</span><span aria-hidden="true">/</span><span>{{ spaceName }}</span><span v-if="status" class="post-status"><PostStatusPill :status="status" interactive :busy="statusBusy" @view="emit('viewChanges')" @discard="emit('discardChanges')" @publish="emit('publish')" /></span></div>
    <div class="document-actions">
      <button v-if="opensSignedOutDialog && signedOut" type="button" class="signed-out-state" aria-haspopup="dialog" @click="emit('showSignedOut')"><span class="i-carbon-warning" aria-hidden="true"></span>{{ shortText }}<span class="i-carbon-information" aria-hidden="true"></span></button>
      <span v-else-if="failing" class="save-status err" role="alert"><span class="i-carbon-warning" aria-hidden="true"></span>{{ statusText }}</span>
      <span v-else-if="statusText" class="save-status" role="status"><span v-if="saveState === 'saving'" class="spinner" aria-hidden="true"></span>{{ statusText }}</span>
      <button v-if="signedOut" type="button" @click="emit('signIn')">{{ t('header.signIn') }}</button>
      <ReasonButton :disabled="unusable" :reason="unusable ? '' : saveReason" @click="failed ? emit('retry') : emit('save')">{{ failed ? t('header.retry') : t('header.saveDraft') }}</ReasonButton>
      <ReasonButton class="primary" :disabled="unusable" :reason="unusable ? '' : publishReason" @click="emit('publish')">{{ primaryLabel === 'publish_changes' ? t('header.publishChanges') : t('header.publishNow') }}<span class="i-carbon-arrow-right" aria-hidden="true"></span></ReasonButton>
    </div>
  </header>
</template>
