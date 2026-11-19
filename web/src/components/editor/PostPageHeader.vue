<script setup lang="ts">
import { computed } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import type { SaveState } from '../../composables/visual-post/header-state'
import type { PostStatus } from '../../api/generated'
import PostStatusPill from '../content/PostStatusPill.vue'

/** `status` is left out for a post that was never saved; `statusBusy` disables the status popover's actions. */
const props = defineProps<{ spaceName: string; saveState: SaveState; primaryLabel: 'publish_now' | 'publish_changes'; primaryDisabled: boolean; blocked: boolean; status?: PostStatus | null; statusBusy?: boolean }>()
const emit = defineEmits<{ save: []; retry: []; signIn: []; publish: []; viewChanges: []; discardChanges: [] }>()
const { t } = usePostPageI18n()
const statusKeys = { not_saved: 'status.notSaved', saving: 'status.saving', saved: 'status.saved', failed: 'status.failed', signed_out: 'status.signedOut' } as const
const failing = computed(() => props.saveState === 'failed' || props.saveState === 'signed_out')
const signedOut = computed(() => props.saveState === 'signed_out')
/** Save draft and Retry are one button, so keyboard focus stays on it when the label changes. */
const failed = computed(() => props.saveState === 'failed')
const statusText = computed(() => props.saveState === 'none' ? '' : t(statusKeys[props.saveState]))
</script>

<template>
  <header class="document-header">
    <div class="document-path"><span>{{ t('header.blog') }}</span><span aria-hidden="true">/</span><span>{{ spaceName }}</span><span v-if="status" class="post-status"><PostStatusPill :status="status" interactive :busy="statusBusy" @view="emit('viewChanges')" @discard="emit('discardChanges')" @publish="emit('publish')" /></span></div>
    <div class="document-actions">
      <span v-if="failing" class="save-status err" role="alert"><span class="i-carbon-warning" aria-hidden="true"></span>{{ statusText }}</span>
      <span v-else-if="statusText" class="save-status" role="status"><span v-if="saveState === 'saving'" class="spinner" aria-hidden="true"></span>{{ statusText }}</span>
      <button v-if="signedOut" type="button" @click="emit('signIn')">{{ t('header.signIn') }}</button>
      <button type="button" :disabled="blocked || signedOut" @click="failed ? emit('retry') : emit('save')">{{ failed ? t('header.retry') : t('header.saveDraft') }}</button>
      <button class="primary" type="button" :disabled="primaryDisabled || signedOut" @click="emit('publish')">{{ primaryLabel === 'publish_changes' ? t('header.publishChanges') : t('header.publishNow') }}<span class="i-carbon-arrow-right" aria-hidden="true"></span></button>
    </div>
  </header>
</template>
