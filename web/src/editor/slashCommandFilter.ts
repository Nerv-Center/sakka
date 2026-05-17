import type { Insertion } from './typstInsertions'

export function filterSlashItems(items: Insertion[], query: string): Insertion[] {
  const eligible = items.filter(i => i.group !== 'format')
  if (!query) return eligible
  const q = query.toLowerCase()
  return eligible.filter(i =>
    i.id.toLowerCase().includes(q) ||
    i.label.toLowerCase().includes(q),
  )
}
