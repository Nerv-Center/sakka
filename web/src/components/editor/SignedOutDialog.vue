<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import type { SignedOutReason } from '../../composables/visual-post/session-gate'
import type { BrowserCopy } from '../../composables/visual-post/header-state'
import { changedWords } from '../../utils/word-count'
import { formatTime } from '../../utils/time-format'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import SourceDiff from './SourceDiff.vue'

type Person = { name: string; username: string }
/**
 * The post page signed out. `account` is the user the page was opened for; `other` is who is signed in now, when the
 * page knows. `before` is the text last saved (empty for a post never saved) and `after` the text in this tab;
 * `unsaved` is false once the server has every change. `savedAt` is the last save in Unix seconds, null when unknown.
 */
const props = defineProps<{ reason: SignedOutReason; account: Person; other?: Person | null; before: string; after: string; unsaved: boolean
  savedAt: number | null; neverSaved: boolean; copy: BrowserCopy; fileName: string }>()
const emit = defineEmits<{ close: []; signIn: [] }>()
const { t, dateLocale } = usePostPageI18n()

const title = computed(() => t(props.reason === 'user_changed' ? 'signedOutDialog.userChanged' : 'signedOutDialog.signedOut'))
const people = computed(() => [
  ...(props.reason === 'user_changed' && props.other ? [{ caption: t('signedOutDialog.signedInNow'), person: props.other, now: true }] : []),
  { caption: t('signedOutDialog.signInAs'), person: props.account, now: false },
])
const changed = computed(() => changedWords(props.before, props.after))
const copyFigure = computed(() => props.copy === 'tab_only' ? t('signedOutDialog.copyTabOnly') : props.copy === 'none' ? t('signedOutDialog.copyNone')
  : formatTime(props.copy.at / 1000, dateLocale.value))
const changesNote = computed(() => props.savedAt !== null ? t('signedOutDialog.since', { time: formatTime(props.savedAt, dateLocale.value) })
  : props.neverSaved ? t('signedOutDialog.notSavedYet') : '')

function download() {
  const url = URL.createObjectURL(new Blob([props.after], { type: 'text/plain;charset=utf-8' })), anchor = document.createElement('a')
  anchor.href = url; anchor.download = props.fileName; anchor.click(); setTimeout(() => URL.revokeObjectURL(url), 1000)
}
/** Whether the last Copy text worked; cleared when the text changes, so the button offers to copy the new text. */
const copied = ref<boolean | null>(null)
watch(() => props.after, () => { copied.value = null })
async function copyText() {
  try { await navigator.clipboard.writeText(props.after); copied.value = true } catch { copied.value = false }
}
</script>

<template>
  <ManagedEditorDialog class="signed-out-dialog" :title="title" :close-label="t('dialog.close', { title: t('signedOutDialog.name') })" @close="emit('close')">
    <template #heading="{ titleId }">
      <span class="signed-out-tile" aria-hidden="true"><span :class="reason === 'user_changed' ? 'i-carbon-user-multiple' : 'i-carbon-locked'"></span></span>
      <div class="signed-out-title"><p v-if="unsaved" class="signed-out-eyebrow">{{ t('signedOutDialog.notSaved') }}</p><h2 :id="titleId">{{ title }}</h2></div>
    </template>
    <div class="signed-out-body">
      <div class="signed-out-accounts">
        <div v-for="row in people" :key="row.caption" class="signed-out-account" :class="{ now: row.now }">
          <span class="face" aria-hidden="true">{{ row.person.name.charAt(0).toUpperCase() }}</span>
          <div class="who"><div class="caption">{{ row.caption }}</div><div class="name">{{ row.person.name }}</div><div class="username">{{ t('signedOutDialog.username', { username: row.person.username }) }}</div></div>
        </div>
      </div>
      <template v-if="unsaved">
        <dl class="signed-out-figures">
          <div><dt>{{ t('signedOutDialog.notSaved') }}</dt><dd><span class="added">{{ t('signedOutDialog.added', { n: changed.added }) }}</span><span v-if="changed.removed" class="removed">{{ t('signedOutDialog.removed', { n: changed.removed }) }}</span><span class="unit">{{ t('signedOutDialog.words', changed.added + changed.removed) }}</span></dd></div>
          <div :class="{ missing: copy === 'none' }"><dt>{{ t('signedOutDialog.copy') }}</dt><dd>{{ copyFigure }}</dd></div>
        </dl>
        <h3 class="signed-out-changes">{{ t('signedOutDialog.changes') }}<span v-if="changesNote">{{ changesNote }}</span></h3>
        <SourceDiff :before="before" :after="after" layout="unified" />
      </template>
      <p v-else class="signed-out-saved">{{ t('signedOutDialog.allSaved') }}</p>
    </div>
    <div class="modal-actions">
      <button type="button" @click="download"><span class="i-carbon-download" aria-hidden="true"></span>{{ t('signedOutDialog.download') }}</button>
      <button type="button" @click="copyText"><span class="i-carbon-copy" aria-hidden="true"></span>{{ copied === null ? t('signedOutDialog.copyText') : copied ? t('signedOutDialog.copied') : t('signedOutDialog.notCopied') }}</button>
      <span class="signed-out-gap"></span>
      <button type="button" @click="emit('close')">{{ t('signedOutDialog.keepWriting') }}</button>
      <button type="button" class="primary" @click="emit('signIn')"><span class="i-carbon-login" aria-hidden="true"></span>{{ t('header.signIn') }}</button>
    </div>
  </ManagedEditorDialog>
</template>

<style>
/* The danger red is too dark for text on the dark surfaces, so text uses a lighter red there; icons and borders keep it. */
.signed-out-dialog { --signed-out-text: var(--admin-danger); }
[data-admin-theme='dark'] .signed-out-dialog { --signed-out-text: #fca5a5; }
.managed-dialog.signed-out-dialog { max-width: 700px; padding: 0; border-top: 3px solid var(--admin-danger); }
.signed-out-dialog .dialog-heading { align-items: flex-start; justify-content: flex-start; gap: 16px; margin: 0; padding: 22px 22px 18px 24px; }
.signed-out-tile { display: grid; flex: none; place-items: center; width: 44px; height: 44px; border-radius: 8px; background: color-mix(in srgb, var(--admin-danger) 14%, transparent); color: var(--admin-danger); }
.signed-out-tile > span { width: 22px; height: 22px; }
.signed-out-title { flex: 1; min-width: 0; }
.signed-out-eyebrow { margin: 1px 0 2px; color: var(--signed-out-text); font: 600 10px/1.5 ui-monospace, monospace; letter-spacing: .12em; text-transform: uppercase; }
.signed-out-body { display: grid; gap: 14px; padding: 0 24px 4px; }
.signed-out-accounts { overflow: hidden; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-bg); }
.signed-out-account { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 12px; align-items: center; padding: 12px 14px; }
.signed-out-account + .signed-out-account { border-top: 1px solid var(--admin-border); }
.signed-out-account .face { display: grid; place-items: center; width: 36px; height: 36px; border: 2px solid var(--admin-accent); border-radius: 50%; font: 600 16px/1 var(--admin-font-display); }
.signed-out-account.now { background: var(--admin-surface); }
.signed-out-account.now .face { border: 1px solid var(--admin-control-border); color: var(--admin-muted); }
.signed-out-account .caption { color: var(--admin-muted); font-size: 11px; }
.signed-out-account .name { font-weight: 600; overflow-wrap: anywhere; }
.signed-out-account.now .name { font-weight: 500; }
.signed-out-account .username { color: var(--admin-muted); font: 12px/1.4 ui-monospace, monospace; overflow-wrap: anywhere; }
.managed-dialog dl.signed-out-figures { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0; margin: 0; overflow: hidden; border: 1px solid var(--admin-border); border-radius: 6px; }
.managed-dialog dl.signed-out-figures > div { display: block; padding: 10px 14px; }
.managed-dialog dl.signed-out-figures > div + div { border-left: 1px solid var(--admin-border); }
.signed-out-figures dt { font-size: 11px; }
.managed-dialog .signed-out-figures dd { margin-top: 2px; font: 600 17px/1.3 var(--admin-font-display); }
.signed-out-figures .added { color: var(--admin-success); }
.signed-out-figures .removed { margin-left: 8px; color: var(--signed-out-text); }
.signed-out-figures .unit { margin-left: 4px; color: var(--admin-muted); font: 400 12px ui-sans-serif, system-ui, sans-serif; }
.signed-out-figures .missing dd { color: var(--signed-out-text); }
.signed-out-changes { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; margin: 2px 0 -6px; font-size: 12px; font-weight: 600; }
.signed-out-changes span { color: var(--admin-muted); font-weight: 400; }
.signed-out-saved { margin: 0; }
.managed-dialog.signed-out-dialog .modal-actions { position: sticky; bottom: 0; justify-content: flex-start; margin-top: 18px; padding: 16px 24px 20px; background: var(--admin-bg); }
.signed-out-dialog .modal-actions button { display: inline-flex; align-items: center; gap: 8px; }
.signed-out-dialog .modal-actions button > span { width: 16px; height: 16px; }
.signed-out-gap { flex: 1; }
@media (max-width: 700px) {
  .managed-dialog.signed-out-dialog { padding: 0; }
  .signed-out-dialog .dialog-heading { gap: 12px; padding: 18px 16px 14px; }
  .signed-out-tile { width: 36px; height: 36px; }
  .signed-out-dialog h2 { font-size: 20px; }
  .signed-out-body { padding: 0 16px 4px; }
  .managed-dialog dl.signed-out-figures { grid-template-columns: 1fr; }
  .managed-dialog dl.signed-out-figures > div { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; padding: 8px 12px; }
  .managed-dialog dl.signed-out-figures > div + div { border-left: 0; border-top: 1px solid var(--admin-border); }
  .managed-dialog.signed-out-dialog .modal-actions { padding: 14px 16px 16px; }
  .signed-out-gap { display: none; }
  .signed-out-dialog .modal-actions button { flex: 1 1 calc(50% - 4px); justify-content: center; }
  .signed-out-dialog .modal-actions button.primary { flex-basis: 100%; order: -1; }
}
</style>
