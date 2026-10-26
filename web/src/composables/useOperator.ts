import { readonly, ref, watch } from 'vue'
import { Type } from '@sinclair/typebox'
import { request } from '@/api/http-request'
import { useAuth } from './useAuth'

const operator = ref(false)
let owner: number | null = null
let pending: Promise<void> | null = null
let generation = 0
let loaded = false

/** Capability hints never substitute for the server's current permission gate. */
export function useOperator(watchUser = true) {
  const { user } = useAuth()
  async function refreshOperator(force = false) {
    const id = user?.value?.role === 'admin' ? user.value.id : null
    if (id !== owner) { owner = id; operator.value = false; ++generation; pending = null; loaded = false }
    if (id === null) return
    if (pending) return pending
    if (!force && loaded) return
    const seq = generation
    pending = request('/auth/capabilities', {}, Type.Object({ operator: Type.Boolean() }))
      .then(value => { if (seq === generation) { operator.value = value.operator; loaded = true } })
      .catch(() => { if (seq === generation) operator.value = false })
      .finally(() => { if (seq === generation) pending = null; loaded = false })
    return pending
  }
  if (watchUser) watch(() => [user?.value?.id, user?.value?.role], () => { void refreshOperator() }, { immediate: true })
  return { isOperator: readonly(operator), refreshOperator }
}
