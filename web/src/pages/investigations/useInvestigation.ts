import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue'
import * as api from '@/api/investigations'
import { HttpError } from '@/api/http-error'

/** One visible grant; deadlines and generation checks bound every private response. */
export function useInvestigation(text: (key: string) => string) {
  const grant = ref<api.InvestigationRecord | null>(null)
  const post = shallowRef<api.InvestigationPostContent | null>(null)
  const file = shallowRef<api.InvestigationFile | null>(null)
  const loading = ref(false)
  const ending = ref(false)
  const error = ref('')
  const remaining = ref(0)
  const isOpen = computed(() => grant.value?.status === 'active' && remaining.value > 0 && !error.value)
  let generation = 0
  let controller = new AbortController()
  let deadline = 0
  let timer: ReturnType<typeof setInterval> | undefined
  let polling = false
  let lastCheck = 0

  function deadlineFor(record: api.InvestigationRecord, started: number) {
    // A whole-second server timestamp can understate the current time by one second.
    return started + Math.max(0, record.expires_at - record.server_now - 1) * 1000
  }

  function clearBytes() { post.value = null; file.value = null }
  function invalidate() { ++generation; controller.abort(); controller = new AbortController(); clearBytes(); loading.value = false }
  function tick() {
    if (!grant.value || grant.value.status !== 'active') return
    remaining.value = Math.max(0, Math.ceil((deadline - performance.now()) / 1000))
    if (!remaining.value) {
      invalidate()
      grant.value = { ...grant.value, status: 'expired' }
    }
  }
  function fail(cause: unknown) {
    invalidate()
    error.value = cause instanceof HttpError && (cause.status === 403 || cause.status === 401)
      ? text('denied') : cause instanceof Error ? cause.message : text('readFailed')
  }
  async function refreshClosed(seq: number, id: string) {
    const current = await api.getInvestigation(id, controller.signal)
    if (seq !== generation || current.status === 'active') return false
    grant.value = current
    error.value = ''
    return true
  }
  async function check() {
    if (polling || !isOpen.value || !grant.value) return
    polling = true
    const seq = generation
    const started = performance.now()
    const id = grant.value.id
    try {
      const current = await api.getInvestigation(id, controller.signal)
      if (seq !== generation) return
      grant.value = current
      deadline = Math.min(deadline, deadlineFor(current, started))
      if (current.status !== 'active') invalidate()
      else tick()
    } catch (cause) { if (seq === generation) fail(cause) }
    finally { polling = false }
  }
  async function open(record: api.InvestigationRecord, started = performance.now(), fresh = false) {
    invalidate()
    const seq = generation
    grant.value = record
    error.value = ''
    loading.value = true
    lastCheck = performance.now()
    try {
      const current = fresh ? await api.getInvestigation(record.id, controller.signal) : record
      if (seq !== generation) return
      grant.value = current
      deadline = deadlineFor(current, started)
      tick()
      if (current.status !== 'active' || seq !== generation) return
      const content = current.reference.kind === 'post'
        ? await api.getInvestigationPost(current.id, controller.signal)
        : await api.getInvestigationFile(current.id, controller.signal)
      tick()
      if (seq !== generation || !isOpen.value) return
      if ('blob' in content) file.value = content
      else post.value = content
      grant.value = { ...current, views: current.views + 1 }
    } catch (cause) {
      if (seq === generation) {
        fail(cause)
        if (cause instanceof HttpError && cause.status === 410) {
          try { await refreshClosed(generation, record.id) } catch { /* Keep the delivery error and cleared content. */ }
        }
      }
    }
    finally { if (seq === generation) loading.value = false }
  }
  async function end() {
    if (!grant.value || ending.value) return
    const id = grant.value.id
    invalidate()
    const seq = generation
    ending.value = true
    error.value = ''
    try {
      await api.endInvestigation(id, controller.signal)
      if (seq === generation && grant.value) {
        grant.value = { ...grant.value, status: 'revoked', ended_at: null }
        try {
          if (!await refreshClosed(seq, id) && seq === generation) error.value = text('recordFailed')
        } catch { if (seq === generation) error.value = text('recordFailed') }
      }
    } catch { if (seq === generation) error.value = text('endFailed') }
    finally { ending.value = false }
  }
  function close() { invalidate(); grant.value = null; error.value = '' }
  function visible() { tick(); if (document.visibilityState === 'visible') void check() }
  onMounted(() => {
    timer = setInterval(() => {
      tick()
      if (performance.now() - lastCheck >= 15_000) { lastCheck = performance.now(); void check() }
    }, 250)
    document.addEventListener('visibilitychange', visible)
  })
  onUnmounted(() => { invalidate(); clearInterval(timer); document.removeEventListener('visibilitychange', visible) })
  return { grant, post, file, loading, ending, error, remaining, isOpen, open, end, close }
}
