import { onScopeDispose, ref, toValue, watch, type MaybeRefOrGetter, type Ref } from 'vue'
import { searchDestinations, type DestinationSearch } from '@/api/space-navigation'
import type { DestinationPage } from '@/api/generated'
import { toErrorMessage } from '@/utils/error'

export function useDestinations(space: MaybeRefOrGetter<string>, query: Ref<DestinationSearch>, enabled: MaybeRefOrGetter<boolean> = true) {
  const items = ref<DestinationPage['items']>([]), cursor = ref<string | null>(null)
  const loading = ref(false), error = ref('')
  let sequence = 0, controller: AbortController | undefined, timer: ReturnType<typeof setTimeout> | undefined
  async function load(more = false) {
    if (!toValue(enabled)) return
    controller?.abort(); controller = new AbortController()
    const current = ++sequence
    loading.value = true; error.value = ''
    try {
      const result = await searchDestinations(toValue(space), { ...query.value, limit: 25, cursor: more ? cursor.value ?? undefined : undefined }, controller.signal)
      if (current !== sequence) return
      items.value = more ? [...items.value, ...result.items] : result.items
      cursor.value = result.next_cursor ?? null
    } catch (e) { if (current === sequence && !controller.signal.aborted) error.value = toErrorMessage(e, 'Could not load destinations. Try again.') }
    finally { if (current === sequence) loading.value = false }
  }
  watch([() => toValue(space), query, () => toValue(enabled)], () => {
    controller?.abort(); sequence++; clearTimeout(timer)
    items.value = []; cursor.value = null; error.value = ''; loading.value = true
    if (!toValue(enabled)) { loading.value = false; return }
    timer = setTimeout(() => { void load() }, 150)
  }, { deep: true, immediate: true })
  onScopeDispose(() => { controller?.abort(); sequence++; clearTimeout(timer) })
  return { items, cursor, loading, error, load }
}
