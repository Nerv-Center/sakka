<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import type { SignedOutReason } from '../../composables/visual-post/session-gate'
import type { BrowserCopy } from '../../composables/visual-post/header-state'
import { changedWords } from '../../utils/word-count'
import { formatTime } from '../../utils/time-format'
import { licenseName } from '../../data/licenses'
import type { PostEditableMetadata } from '../../editor/visual/document-types'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import SourceDiff from './SourceDiff.vue'
import ToggleSwitch from '../ui/ToggleSwitch.vue'

type Person = { name: string; username: string }
/**
 * The post page signed out. `account` is the user the page was opened for; `other` is who is signed in now, when the
 * page knows. `before` is the text last saved (empty for a post never saved) and `after` the text in this tab;
 * `unsaved` is false once the server has every change. `savedAt` is the last save in Unix seconds, null when unknown.
 * `beforeMetadata` and `afterMetadata` are the post's settings last saved (for a post never saved, the ones it opened
 * with) and in this tab. `defaultLicense` is the name of the licence a post without one gets. Download asks the page
 * for the post file, since only the page has the whole draft; `downloading` disables it until that file is saved.
 * `textOnly` is set when the last download saved the text without the settings.
 */
const props = defineProps<{ reason: SignedOutReason; account: Person; other?: Person | null; before: string; after: string; unsaved: boolean
  savedAt: number | null; neverSaved: boolean; copy: BrowserCopy; beforeMetadata: PostEditableMetadata; afterMetadata: PostEditableMetadata
  defaultLicense: string; downloading?: boolean; textOnly?: boolean }>()
const emit = defineEmits<{ close: []; signIn: []; download: [] }>()
const { t, dateLocale } = usePostPageI18n()

const title = computed(() => t(props.reason === 'user_changed' ? 'signedOutDialog.userChanged' : 'signedOutDialog.signedOut'))
const people = computed(() => [
  ...(props.reason === 'user_changed' && props.other ? [{ caption: t('signedOutDialog.signedInNow'), person: props.other, now: true }] : []),
  { caption: t('signedOutDialog.signInAs'), person: props.account, now: false },
])
const changed = computed(() => changedWords(props.before, props.after))

/**
 * The settings the post page edits, in the page's order: title and summary from the manuscript, then Article settings.
 * `parent` is the parent's category and slug together. `draft` and `publishAt` change only through the server.
 */
const settingKeys = ['title', 'summary', 'tags', 'byline', 'date', 'visibility', 'cover', 'license', 'sticky', 'parent'] as const
type SettingKey = typeof settingKeys[number]
const settingLabels = { title: 'manuscript.title', summary: 'manuscript.summary', tags: 'settings.tags', byline: 'settings.byline', date: 'settings.date',
  visibility: 'settings.visibility', cover: 'settings.cover', license: 'settings.licence', sticky: 'settings.pinned', parent: 'settings.parent' } as const
const visibilityNames: Record<string, 'settings.public' | 'settings.unlisted' | 'settings.private'> = { public: 'settings.public', unlisted: 'settings.unlisted', private: 'settings.private' }
/** A setting's value as the post page shows it: text, marked `empty` when it stands for no value, or a switch's state. */
type SettingValue = { text: string; empty: boolean } | { on: boolean }
function settingValue(key: SettingKey, metadata: PostEditableMetadata): SettingValue {
  const text = (value: string, none = t('signedOutDialog.noValue')) => value ? { text: value, empty: false } : { text: none, empty: true }
  switch (key) {
    case 'title': return text(metadata.title, t('publish.untitled'))
    case 'summary': return text(metadata.summary)
    case 'tags': return text(metadata.tags.join(', '))
    case 'byline': return text(metadata.byline)
    case 'date': return text(metadata.date)
    case 'visibility': return text(visibilityNames[metadata.visibility] ? t(visibilityNames[metadata.visibility]!) : metadata.visibility)
    // Covers stored by the old editor as `/media/<name>` show as `<name>`, as Article settings shows them.
    case 'cover': return text(metadata.cover?.replace(/^\/media\//, '') ?? '', t('settings.noCover'))
    case 'license': return { text: metadata.license ? licenseName(metadata.license)! : t('settings.siteDefault', { name: props.defaultLicense }), empty: false }
    case 'sticky': return { on: metadata.sticky }
    case 'parent': return text(metadata.parentSlug ? metadata.parentCategory ? `/${metadata.parentCategory}/${metadata.parentSlug}` : metadata.parentSlug : '', t('settings.noParent'))
  }
}
const sameValue = (a: SettingValue, b: SettingValue) => 'on' in a ? 'on' in b && a.on === b.on : 'text' in b && a.text === b.text && a.empty === b.empty
/** Each setting that shows a different value in this tab than last saved, with both values. */
const changedSettings = computed(() => settingKeys
  .map(key => ({ key, label: t(settingLabels[key]), values: [{ side: 'was', value: settingValue(key, props.beforeMetadata) }, { side: 'now', value: settingValue(key, props.afterMetadata) }] }))
  .filter(row => !sameValue(row.values[0]!.value, row.values[1]!.value)))
/** The word count and the text comparison show when the text changed, and also when no setting differs, so Not saved always has a figure. */
const textChanged = computed(() => props.before !== props.after || !changedSettings.value.length)
const copyFigure = computed(() => props.copy === 'tab_only' ? t('signedOutDialog.copyTabOnly') : props.copy === 'none' ? t('signedOutDialog.copyNone')
  : formatTime(props.copy.at / 1000, dateLocale.value))
const changesNote = computed(() => props.savedAt !== null ? t('signedOutDialog.since', { time: formatTime(props.savedAt, dateLocale.value) })
  : props.neverSaved ? t('signedOutDialog.notSavedYet') : '')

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
          <div><dt>{{ t('signedOutDialog.notSaved') }}</dt><dd><template v-if="textChanged"><span class="added">{{ t('signedOutDialog.added', { n: changed.added }) }}</span><span v-if="changed.removed" class="removed">{{ t('signedOutDialog.removed', { n: changed.removed }) }}</span><span class="unit">{{ t('signedOutDialog.words', changed.added + changed.removed) }}</span></template><span v-if="changedSettings.length" class="settings-count" :class="{ next: textChanged }">{{ t('signedOutDialog.settings', { n: changedSettings.length }, changedSettings.length) }}</span></dd></div>
          <div :class="{ missing: copy === 'none' }"><dt>{{ t('signedOutDialog.copy') }}</dt><dd>{{ copyFigure }}</dd></div>
        </dl>
        <h3 class="signed-out-changes">{{ t('signedOutDialog.changes') }}<span v-if="changesNote">{{ changesNote }}</span></h3>
        <dl v-if="changedSettings.length" class="signed-out-settings">
          <div v-for="row in changedSettings" :key="row.key" class="signed-out-setting">
            <dt>{{ row.label }}</dt>
            <dd v-for="{ side, value } in row.values" :key="side" :class="side">
              <ToggleSwitch v-if="'on' in value" :model-value="value.on" disabled :aria-label="row.label" />
              <span v-else :class="{ empty: value.empty }">{{ value.text }}</span>
            </dd>
          </div>
        </dl>
        <SourceDiff v-if="textChanged" :before="before" :after="after" layout="unified" />
      </template>
      <p v-else class="signed-out-saved">{{ t('signedOutDialog.allSaved') }}</p>
    </div>
    <div class="modal-actions">
      <button type="button" :disabled="downloading" @click="emit('download')"><span class="i-carbon-download" aria-hidden="true"></span>{{ t('signedOutDialog.download') }}</button>
      <button type="button" @click="copyText"><span class="i-carbon-copy" aria-hidden="true"></span>{{ copied === null ? t('signedOutDialog.copyText') : copied ? t('signedOutDialog.copied') : t('signedOutDialog.notCopied') }}</button>
      <span class="signed-out-gap"></span>
      <button type="button" @click="emit('close')">{{ t('signedOutDialog.keepWriting') }}</button>
      <button type="button" class="primary" @click="emit('signIn')"><span class="i-carbon-login" aria-hidden="true"></span>{{ t('header.signIn') }}</button>
      <p v-if="textOnly" class="signed-out-note" role="status">{{ t('signedOutDialog.textOnly') }}</p>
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
.signed-out-figures .added { color: var(--admin-success-text); }
.signed-out-figures .removed { margin-left: 8px; color: var(--signed-out-text); }
.signed-out-figures .unit { margin-left: 4px; color: var(--admin-muted); font: 400 12px ui-sans-serif, system-ui, sans-serif; }
.signed-out-figures .missing dd { color: var(--signed-out-text); }
.signed-out-figures .settings-count.next { display: block; margin-top: 1px; font: 600 13px/1.4 ui-sans-serif, system-ui, sans-serif; }
/* Each changed setting: its name, then the saved value on a removed line and the value in this tab on an added line, coloured as in SourceDiff. */
.managed-dialog dl.signed-out-settings { display: block; margin: 0; overflow: hidden; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-bg); }
.managed-dialog dl.signed-out-settings > div { display: grid; grid-template-columns: 132px minmax(0, 1fr); gap: 0; }
.signed-out-setting + .signed-out-setting { border-top: 1px solid var(--admin-border); }
.signed-out-setting dt { grid-row: 1 / span 2; padding: 6px 10px; border-right: 1px solid var(--admin-border); font-size: 12px; }
.managed-dialog .signed-out-setting dd { display: grid; grid-column: 2; grid-template-columns: 18px minmax(0, 1fr); align-items: center; min-height: 26px; padding: 3px 10px 3px 0; font-size: 13px; }
.signed-out-setting dd::before { text-align: center; font: 700 12px/1.6 ui-monospace, monospace; }
.signed-out-setting .was { background: color-mix(in srgb, var(--admin-danger) 14%, transparent); }
.signed-out-setting .was::before { content: '−'; content: '−' / ''; color: var(--admin-danger); }
.signed-out-setting .now { background: color-mix(in srgb, var(--admin-success) 16%, transparent); }
.signed-out-setting .now::before { content: '+'; content: '+' / ''; color: var(--admin-success-text); }
.signed-out-setting .empty { color: var(--admin-muted); font-style: italic; }
/* The switch only shows a value here; at the faded disabled look its off state is lost against the removed line. */
.signed-out-setting .toggle-switch:disabled { justify-self: start; opacity: 1; cursor: default; }
.signed-out-changes { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; margin: 2px 0 -6px; font-size: 12px; font-weight: 600; }
.signed-out-changes span { color: var(--admin-muted); font-weight: 400; }
.signed-out-saved { margin: 0; }
.managed-dialog.signed-out-dialog .modal-actions { position: sticky; bottom: 0; justify-content: flex-start; margin-top: 18px; padding: 16px 24px 20px; background: var(--admin-bg); }
.signed-out-dialog .modal-actions button { display: inline-flex; align-items: center; gap: 8px; }
.signed-out-dialog .modal-actions button > span { width: 16px; height: 16px; }
.signed-out-gap { flex: 1; }
/* The text-only note is a full-width line under the buttons; `order` keeps it last on narrow screens, where Sign in moves first. */
.signed-out-dialog .modal-actions .signed-out-note { flex: 1 1 100%; order: 1; margin: 4px 0 0; color: var(--admin-muted); font: 12px/1.4 ui-sans-serif, system-ui, sans-serif; overflow-wrap: anywhere; }
@media (max-width: 700px) {
  .managed-dialog.signed-out-dialog { padding: 0; }
  .signed-out-dialog .dialog-heading { gap: 12px; padding: 18px 16px 14px; }
  .signed-out-tile { width: 36px; height: 36px; }
  .signed-out-dialog h2 { font-size: 20px; }
  .signed-out-body { padding: 0 16px 4px; }
  .managed-dialog dl.signed-out-figures { grid-template-columns: 1fr; }
  .managed-dialog dl.signed-out-figures > div { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; padding: 8px 12px; }
  .managed-dialog dl.signed-out-figures > div + div { border-left: 0; border-top: 1px solid var(--admin-border); }
  .managed-dialog .signed-out-figures dd { text-align: right; }
  .managed-dialog dl.signed-out-settings > div { grid-template-columns: minmax(0, 1fr); }
  .signed-out-setting dt { grid-row: auto; padding: 4px 10px; border-right: 0; border-bottom: 1px solid var(--admin-border); }
  .managed-dialog .signed-out-setting dd { grid-column: 1; }
  .managed-dialog.signed-out-dialog .modal-actions { padding: 14px 16px 16px; }
  .signed-out-gap { display: none; }
  .signed-out-dialog .modal-actions button { flex: 1 1 calc(50% - 4px); justify-content: center; }
  .signed-out-dialog .modal-actions button.primary { flex-basis: 100%; order: -1; }
}
</style>
