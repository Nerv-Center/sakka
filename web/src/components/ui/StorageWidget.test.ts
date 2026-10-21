import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { StatsResponse } from '@/api/types'
import StorageWidget from './StorageWidget.vue'

enableAutoUnmount(afterEach)
// The widget remembers its grouping in localStorage.
beforeEach(() => localStorage.clear())

function stats(dbBytes: number | null): StatsResponse {
  return {
    disk: {
      media_bytes: 1024, content_bytes: 2048, output_bytes: 4096, db_bytes: dbBytes,
      total_bytes: 7168 + (dbBytes ?? 0), disk_free: 1_000_000, quota: 0,
    },
    media_types: { images: 1024, video: 0, audio: 0, other: 0 },
    media_file_count: 1,
    backends: [],
  }
}

function render(dbBytes: number | null) {
  return mount(StorageWidget, {
    props: { stats: stats(dbBytes), size: 'md', storageKey: 'storage-widget-test' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
}

function rowText(w: VueWrapper, label: string): string {
  const row = w.findAll('.py-1').find(r => r.text().startsWith(label))
  expect(row, `${label} row`).toBeDefined()
  return row!.text()
}

describe('StorageWidget database size', () => {
  it('shows a database that was not measured as not measured, not as 0 B', async () => {
    const w = render(null)
    expect(rowText(w, 'Database')).toBe('DatabaseNot measured')

    await w.findAll('button').find(b => b.text() === 'By type')!.trigger('click')
    expect(rowText(w, 'System')).toBe('SystemNot measured')
  })

  it('shows a measured database size', () => {
    const w = render(2 * 1024 * 1024)
    expect(rowText(w, 'Database')).toBe('Database2.0 MB')
  })
})
