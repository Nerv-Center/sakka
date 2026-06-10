export type OutlineLevel = 1 | 2 | 3 | 4 | 5 | 6

export interface OutlineItem {
  level: OutlineLevel
  text: string
  line: number
}

export function deriveOutline(body: string): OutlineItem[] {
  const lines = body.split('\n')
  const items: OutlineItem[] = []
  let inCodeFence = false

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!
    if (line.startsWith('```')) {
      inCodeFence = !inCodeFence
      continue
    }
    if (inCodeFence) continue

    const m = line.match(/^(=+)\s+(.+)$/)
    if (m && m[1]!.length >= 1 && m[1]!.length <= 6) {
      items.push({ level: m[1]!.length as OutlineLevel, text: m[2]!.trim(), line: i + 1 })
    }
  }
  return items
}
