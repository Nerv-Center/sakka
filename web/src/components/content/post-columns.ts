import { ref, watch } from 'vue'
import { STORAGE_KEYS } from '@/utils/storage-keys'

export const POST_COLUMNS = ['title', 'location', 'modified', 'date', 'status', 'tags'] as const
export type PostColumn = typeof POST_COLUMNS[number]
export const DEFAULT_POST_COLUMNS: PostColumn[] = ['title', 'location', 'modified', 'status', 'tags']

export function usePostColumns() {
  let initial = DEFAULT_POST_COLUMNS
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(STORAGE_KEYS.POST_COLUMNS) ?? 'null')
    if (Array.isArray(raw)) initial = POST_COLUMNS.filter(key => key === 'title' || raw.includes(key))
  } catch { /* Storage may be unavailable. Use the default columns. */ }
  const columns = ref<PostColumn[]>([...initial])
  watch(columns, value => {
    try { localStorage.setItem(STORAGE_KEYS.POST_COLUMNS, JSON.stringify(value)) }
    catch { /* Column choices still work without persistent storage. */ }
  })
  return columns
}
