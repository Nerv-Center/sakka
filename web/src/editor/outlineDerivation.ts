export interface OutlineItem {
  level: 1 | 2 | 3
  text: string
  line: number
}

export function deriveOutline(body: string): OutlineItem[] {
  const lines = body.split('\n')
  const items: OutlineItem[] = []
  let inCodeFence = false

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    if (line.startsWith('```')) {
      inCodeFence = !inCodeFence
      continue
    }
    if (inCodeFence) continue

    const m = line.match(/^(=+)\s+(.+)$/)
    if (m && m[1].length <= 3) {
      items.push({ level: m[1].length as 1 | 2 | 3, text: m[2].trim(), line: i + 1 })
    }
  }
  return items
}
