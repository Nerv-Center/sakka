<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import { VIDEO_EXTENSIONS, youtubeId } from '../../editor/visual/video-link'
import { formatFileSize } from '../../utils/file-size'

const props = defineProps<{ media: EditorMediaOperations }>()
const emit = defineEmits<{ insert: [value: { kind: 'youtube'; videoId: string } | { kind: 'file'; file: File }]; close: [] }>()
const { t, locale } = useWritingEditorI18n()
const ACCEPT = 'video/mp4,video/webm,video/quicktime,video/ogg,.mp4,.webm,.mov,.ogv,.ogg'
const TITLE_DELAY_MS = 300
const titleId = useId(), linkId = useId(), fileLabelId = useId(), errorId = useId()
const dialog = ref<HTMLDialogElement>(), linkInput = ref<HTMLInputElement>(), fileInput = ref<HTMLInputElement>(), insertButton = ref<HTMLButtonElement>()
const link = ref(''), file = ref<File>(), fileError = ref(false), title = ref<string>()
let returnFocus: HTMLElement | undefined, titleTimer: ReturnType<typeof setTimeout> | undefined, titleRequest: AbortController | undefined

const trimmed = computed(() => link.value.trim())
// A link written without its scheme still names a video; `youtubeId` itself stays strict.
const videoId = computed(() => youtubeId(trimmed.value) ?? (/^[a-z][a-z0-9+.-]*:/i.test(trimmed.value) ? undefined : youtubeId(`https://${trimmed.value}`)))
const unsupportedSite = computed(() => !file.value && !!trimmed.value && !videoId.value)
const canInsert = computed(() => !!file.value || !!videoId.value)

function cancelTitle() {
  clearTimeout(titleTimer); titleTimer = undefined
  titleRequest?.abort(); titleRequest = undefined
}
/** Asks the host for the title 300 ms after the link last changed; any earlier request is aborted. */
watch(videoId, id => {
  cancelTitle(); title.value = undefined
  const ask = props.media.videoTitle
  if (!id || !ask) return
  titleTimer = setTimeout(async () => {
    const request = titleRequest = new AbortController()
    try {
      const found = await ask.call(props.media, id, request.signal)
      if (!request.signal.aborted) title.value = found || undefined
    } catch { /* The row keeps showing the link. */ }
  }, TITLE_DELAY_MS)
})

watch(link, () => { fileError.value = false })
function chooseFile() { fileError.value = false; fileInput.value?.click() }
async function onFile(event: Event) {
  const input = event.target as HTMLInputElement, picked = input.files?.[0]
  input.value = ''
  if (!picked) return
  const name = picked.name.toLowerCase()
  if (!VIDEO_EXTENSIONS.some(extension => name.endsWith(extension))) { fileError.value = true; return }
  fileError.value = false; file.value = picked
  await nextTick(); insertButton.value?.focus()
}
async function removeFile() {
  file.value = undefined
  await nextTick(); linkInput.value?.focus()
}
function insert() {
  if (file.value) emit('insert', { kind: 'file', file: file.value })
  else if (videoId.value) emit('insert', { kind: 'youtube', videoId: videoId.value })
}

onMounted(async () => {
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : undefined
  dialog.value?.showModal()
  await nextTick(); linkInput.value?.focus()
})
onBeforeUnmount(() => { cancelTitle(); dialog.value?.close(); if (returnFocus?.isConnected) returnFocus.focus() })
</script>

<template>
  <dialog ref="dialog" class="insert-video-dialog" :aria-labelledby="titleId" @cancel.prevent="emit('close')">
    <form @submit.prevent="insert">
      <div class="modal-heading">
        <h2 :id="titleId">{{ t('video.title') }}</h2>
        <button type="button" class="close-button" :aria-label="t('video.close')" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button>
      </div>
      <template v-if="file">
        <span :id="fileLabelId" class="field-label">{{ t('video.file') }}</span>
        <div class="file-row" role="group" :aria-labelledby="fileLabelId">
          <span class="i-carbon-video" aria-hidden="true"></span>
          <span class="file-name">{{ file.name }}</span>
          <span class="file-size">{{ formatFileSize(file.size, locale) }}</span>
          <button type="button" class="small" @click="removeFile">{{ t('video.remove') }}</button>
        </div>
      </template>
      <template v-else>
        <label :for="linkId" class="field-label">{{ t('video.link') }}</label>
        <div class="link-row">
          <input :id="linkId" ref="linkInput" v-model="link" type="text" :aria-invalid="unsupportedSite || undefined" :aria-describedby="unsupportedSite ? errorId : undefined" autocomplete="off" spellcheck="false">
          <button type="button" @click="chooseFile"><span class="i-carbon-upload" aria-hidden="true"></span>{{ t('video.uploadFile') }}</button>
        </div>
        <p v-if="unsupportedSite" :id="errorId" class="field-error" role="alert">{{ t('video.unsupportedSite') }}</p>
        <div v-else-if="videoId" class="video-preview">
          <span class="thumbnail">
            <img :src="`https://i.ytimg.com/vi/${videoId}/mqdefault.jpg`" alt="" referrerpolicy="no-referrer">
            <span class="play"><span class="i-carbon-play-filled-alt" aria-hidden="true"></span></span>
          </span>
          <span class="video-text">
            <span class="video-source">{{ t('video.youtube') }}</span>
            <span class="video-title" :title="title ?? trimmed">{{ title ?? trimmed }}</span>
          </span>
        </div>
        <p v-if="fileError" class="field-error" role="alert">{{ t('video.unsupportedFile') }}</p>
      </template>
      <input ref="fileInput" class="file-input" type="file" :accept="ACCEPT" tabindex="-1" aria-hidden="true" @change="onFile">
      <div class="modal-actions">
        <button type="button" @click="emit('close')">{{ t('video.cancel') }}</button>
        <button ref="insertButton" type="submit" class="primary" :disabled="!canInsert">{{ t('video.insert') }}</button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.insert-video-dialog { box-sizing: border-box; width: calc(100% - 32px); max-width: 480px; max-height: calc(100dvh - 40px); margin: auto; overflow: auto; padding: 26px; border: 1px solid var(--admin-control-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 22px 90px #0004; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; }
.insert-video-dialog::backdrop { background: rgb(7 16 30 / .55); }
.modal-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 20px; }
h2 { margin: 0; font: 600 23px/1.25 var(--admin-font-display); letter-spacing: -.01em; }
button { display: inline-flex; align-items: center; justify-content: center; gap: 8px; min-height: 38px; padding: 7px 15px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; cursor: pointer; }
button:disabled { opacity: .55; cursor: default; }
button:focus-visible, input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
button span[class^='i-'] { display: inline-block; width: 16px; height: 16px; }
button.small { min-height: 32px; padding: 4px 11px; font-size: 12px; }
.close-button { display: grid; place-items: center; width: 38px; height: 38px; padding: 0; border: 0; background: transparent; color: var(--admin-muted); }
.close-button span[class^='i-'] { width: 20px; height: 20px; }
.close-button:hover { background: var(--admin-accent-soft); }
.field-label { display: block; margin: 14px 0 6px; font-size: 12px; font-weight: 500; }
.link-row { display: flex; align-items: stretch; gap: 8px; margin-top: 6px; }
.link-row input { flex: 1; min-width: 0; box-sizing: border-box; min-height: 40px; padding: 9px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; text-overflow: ellipsis; }
.link-row input[aria-invalid='true'] { border-color: var(--admin-danger); }
.field-error { margin: 8px 0 0; color: var(--admin-danger); font-size: 12px; }
.video-preview { display: flex; align-items: center; gap: 12px; margin-top: 12px; padding: 8px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-bg); }
.thumbnail { position: relative; flex: none; width: 128px; aspect-ratio: 16 / 9; overflow: hidden; border-radius: 3px; background: var(--admin-accent-soft); }
.thumbnail img { display: block; width: 100%; height: 100%; object-fit: cover; }
.play { position: absolute; top: 50%; left: 50%; display: grid; width: 30px; height: 21px; margin: -10px 0 0 -15px; place-items: center; border-radius: 5px; background: #c4302b; color: #fff; }
.play span[class^='i-'] { width: 12px; height: 12px; }
.video-text { display: flex; flex-direction: column; min-width: 0; }
.video-source { color: var(--admin-muted); font-size: 11px; }
.video-title { overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.file-row { display: flex; align-items: center; gap: 10px; margin-top: 6px; padding: 9px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); }
.file-row > span[class^='i-'] { flex: none; width: 18px; height: 18px; color: var(--admin-muted); }
.file-name { flex: 1; min-width: 0; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.file-size { flex: none; color: var(--admin-muted); font-size: 12px; }
.file-input { display: none; }
.modal-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--admin-border); }
.primary { border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
@media (max-width: 700px) {
  .insert-video-dialog { padding: 20px; }
  .link-row { flex-wrap: wrap; }
  button, .close-button { min-height: 44px; }
  button.small { min-height: 44px; }
  .close-button { width: 44px; height: 44px; }
}
</style>
