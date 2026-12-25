import { computed, ref, watch, type Ref } from 'vue'
import { HttpError } from '@/api/http-error'
import { getMediaConfig, uploadMedia } from '@/api/media'
import { PartialUploadError } from '@/api/media-upload'
import type { MediaConfigResponse } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

export function useMediaPageUpload(
  config: Ref<MediaConfigResponse | null>,
  error: Ref<string>,
  targetSpace: () => string | undefined | null,
  target: {
    isPrivate: () => boolean,
    /** The storage chosen on the space's page. */
    storage: () => string | null | undefined,
    reload: () => Promise<void>,
  },
  reloadAfterUpload: () => Promise<void>,
  reloadUsage: () => void,
) {
  const showUpload = ref(false)
  const uploading = ref(false)
  const fileInputRef = ref<HTMLInputElement | null>(null)
  const refreshingDestinations = ref(false)
  const refreshFailed = ref(false)
  const defaultChanged = ref(false)
  const settingsForbidden = ref(false)

  async function loadInitialDestinations() {
    try {
      config.value = await getMediaConfig()
    } catch (e: unknown) {
      // Writers can use the server default without access to storage settings.
      if (!(e instanceof HttpError && e.status === 403)) throw e
      settingsForbidden.value = true
    }
  }

  // Null follows the default. An empty string requires a fresh selection.
  const backendChoice = ref<string | null>(null)
  // A choice counts for one upload to the space it was made for, while the person can see it.
  function clearBackendChoice() { backendChoice.value = null }
  watch(targetSpace, clearBackendChoice, { flush: 'sync' })
  watch(showUpload, open => { if (!open) clearBackendChoice() }, { flush: 'sync' })
  const uploadBackends = computed(() => refreshFailed.value
    ? []
    : (config.value?.backends ?? []).filter(backend => backend.upload_available))
  const effectiveDefault = computed(() => {
    if (refreshFailed.value) return null
    const own = target.storage()
    if (own) return uploadBackends.value.some(backend => backend.name === own) ? own : null
    const name = target.isPrivate() ? config.value?.private_upload_default : config.value?.upload_default
    return name ?? null
  })
  const uploadBackend = computed({
    get: () => backendChoice.value ?? effectiveDefault.value ?? '',
    set: (name: string) => { backendChoice.value = name === effectiveDefault.value ? null : name },
  })
  const isS3 = (name: string) => config.value?.backends.some(backend => backend.name === name && backend.type === 's3') ?? false
  const privateToS3 = computed(() => target.isPrivate() && isS3(uploadBackend.value))
  const hasSelectedBackend = computed(() => uploadBackends.value.some(backend => backend.name === uploadBackend.value))
  const destinationReady = computed(() => settingsForbidden.value || hasSelectedBackend.value)
  const canUpload = computed(() => targetSpace() !== null && destinationReady.value)
  const showBackendPicker = computed(() => uploadBackends.value.length > 0
    && (uploadBackends.value.length > 1 || !effectiveDefault.value || backendChoice.value === ''))
  const dragging = ref(false)
  let dragCounter = 0

  function onDragEnter(event: DragEvent) {
    event.preventDefault()
    dragCounter++
    if (event.dataTransfer?.types.includes('Files') && canUpload.value && !uploading.value) dragging.value = true
  }

  function onDragLeave(event: DragEvent) {
    event.preventDefault()
    dragCounter--
    if (dragCounter <= 0) { dragCounter = 0; dragging.value = false }
  }

  async function refreshDestinations(previousDefault?: string) {
    refreshingDestinations.value = true
    try {
      const [media] = await Promise.all([getMediaConfig(), target.reload()])
      config.value = media
      if (backendChoice.value && !hasSelectedBackend.value) backendChoice.value = ''
      defaultChanged.value = !!previousDefault && previousDefault !== effectiveDefault.value
    } catch {
      refreshFailed.value = true
    } finally {
      refreshingDestinations.value = false
    }
  }

  async function submitFiles(files: FileList, closeOnSuccess: boolean) {
    if (uploading.value || !files.length) return
    const space = targetSpace()
    if (space === null || !destinationReady.value) {
      showUpload.value = true
      return
    }

    uploading.value = true
    error.value = ''
    defaultChanged.value = false
    const backend = backendChoice.value || undefined
    const expectedDefault = backend ? undefined : effectiveDefault.value ?? undefined
    try {
      await uploadMedia(files, space, backend, expectedDefault)
      clearBackendChoice()
      if (closeOnSuccess) showUpload.value = false
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Could not upload the files. Try again.')
      const cause = e instanceof PartialUploadError ? e.cause : e
      if (cause instanceof HttpError && (cause.status === 409 || (cause.status === 400 && backend !== undefined))) {
        showUpload.value = true
        if (!settingsForbidden.value) await refreshDestinations(expectedDefault)
      }
    } finally {
      reloadUsage()
      try {
        await reloadAfterUpload()
      } finally {
        uploading.value = false
      }
    }
  }

  async function onDrop(event: DragEvent) {
    event.preventDefault()
    dragCounter = 0
    dragging.value = false
    const files = event.dataTransfer?.files
    if (files) await submitFiles(files, false)
  }

  function triggerFileInput() {
    if (canUpload.value && !uploading.value) fileInputRef.value?.click()
  }

  async function handleFileSelect(event: Event) {
    const input = event.target as HTMLInputElement
    if (input.files) await submitFiles(input.files, true)
    input.value = ''
  }

  return {
    settingsForbidden, loadInitialDestinations,
    showUpload, uploading, fileInputRef, uploadBackends, uploadBackend, effectiveDefault, isS3, privateToS3,
    canUpload, showBackendPicker, defaultChanged, dragging, refreshingDestinations, refreshFailed,
    onDragEnter, onDragLeave, onDrop, triggerFileInput, handleFileSelect,
  }
}
