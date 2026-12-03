import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { DiskUsage, StatsResponse } from '@/api/types'
import StorageWidget from './StorageWidget.vue'

enableAutoUnmount(afterEach)
// The widget remembers its grouping in localStorage.
beforeEach(() => localStorage.clear())

function stats(disk: Partial<DiskUsage>): StatsResponse {
  return {
    disk: {
      media_bytes: 1024, content_bytes: 2048, output_bytes: 4096, db_bytes: 0,
      total_bytes: 7168, disk_free: 1_000_000, upload_bytes: 0,
      ...disk,
    },
    media_types: { images: 1024, video: 0, audio: 0, other: 0 },
    media_file_count: 1,
    backends: [],
  }
}

function render(disk: Partial<DiskUsage>, size: 'md' | 'lg' = 'md') {
  return mount(StorageWidget, {
    props: { stats: stats(disk), size, storageKey: 'storage-widget-test' },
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
    const w = render({ db_bytes: null })
    expect(rowText(w, 'Database')).toBe('DatabaseNot measured')

    await w.findAll('button').find(b => b.text() === 'By type')!.trigger('click')
    expect(rowText(w, 'System')).toBe('SystemNot measured')
  })

  it('shows a measured database size', () => {
    const w = render({ db_bytes: 2 * 1024 * 1024, total_bytes: 7168 + 2 * 1024 * 1024 })
    expect(rowText(w, 'Database')).toBe('Database2.0 MB')
  })
})

describe('StorageWidget free space', () => {
  it('shows free space that was not measured as not measured, and no full-disk warning', () => {
    const w = render({ disk_free: null })
    expect(w.text()).toContain('Free space not measured')
    expect(w.text()).not.toContain('Almost out of space')
    expect(w.text()).not.toContain('/ ')
  })

  it('shows not measured on the free space figure of the large widget', () => {
    const w = render({ disk_free: null }, 'lg')
    const free = w.findAll('.text-center').find(el => el.text().endsWith('Free'))
    expect(free, 'free space figure').toBeDefined()
    expect(free!.text()).toBe('Not measuredFree')
  })

  it('shows measured free space', () => {
    const w = render({ disk_free: 2 * 1024 * 1024 })
    expect(w.text()).toContain('2.0 MB free')
  })
})

describe('StorageWidget folder sizes', () => {
  it('shows a folder that was not measured as not measured, not as 0 B', () => {
    const w = render({ media_bytes: null, total_bytes: 2048 + 4096 })
    expect(rowText(w, 'Media')).toBe('MediaNot measured')
  })
})
