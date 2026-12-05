import { describe, expect, it } from 'vitest'

// Happy DOM does no layout, so the width cap is read from each page's source.
const pages = import.meta.glob<string>('./*Settings.vue', { query: '?raw', import: 'default', eager: true })

describe('settings pages share one content width', () => {
  for (const [path, source] of Object.entries(pages)) {
    const caps = [...source.matchAll(/\bmax-w-(\d?xl)\b/g)].map(match => match[0])
    if (caps.length === 0) continue
    it(`${path} caps its cards at 768 px (max-w-3xl)`, () => {
      expect(caps.filter(cap => cap !== 'max-w-3xl')).toEqual([])
    })
  }
})
