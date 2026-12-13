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

function render(disk: Partial<DiskUsage>, size: 'sm' | 'md' | 'lg' = 'md') {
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

  it('counts generated image variants with the build, so Media is the uploaded files', () => {
    const w = render({ media_bytes: 1110, media_derived_bytes: 611, output_bytes: 1000, total_bytes: 1110 + 611 + 2048 + 1000 })
    expect(rowText(w, 'Media')).toBe('Media1.1 KB')
    expect(rowText(w, 'Build')).toBe('Build1.6 KB')
  })

  it('keeps the build size when the media folder could not be read', () => {
    const w = render({ media_bytes: null, media_derived_bytes: null, output_bytes: 1000, total_bytes: 2048 + 1000 })
    expect(rowText(w, 'Build')).toBe('Build1000 B')
  })
})

describe('StorageWidget site upload cap', () => {
  const GB = 1024 ** 3
  /** The header: heading, value and the figure on the right. */
  const header = (w: VueWrapper) => w.get('.items-baseline')

  it('shows uploads against the cap with a percent figure and one bar', () => {
    const w = render({ upload_bytes: 18.4 * GB, upload_cap_bytes: 50 * GB })
    const head = header(w)
    expect(head.find('.uppercase').text()).toBe('Uploads')
    expect(head.find('.font-bold').text()).toBe('18.4 GB of 50.0 GB')
    expect(head.text()).toContain('37% used')
    expect(head.text()).not.toContain('free')
    const bar = w.get('[role="progressbar"]')
    expect(bar.attributes('aria-valuenow')).toBe('37')
    expect(bar.findAll('div')).toHaveLength(1)
  })

  it('rounds the used figure down against the cap', () => {
    const w = render({ upload_bytes: 2093796557, upload_cap_bytes: 2 * GB })
    expect(header(w).find('.font-bold').text()).toBe('1.9 GB of 2.0 GB')
  })

  it('states the real percent over the cap and stops the bar at 100', () => {
    const w = render({ upload_bytes: 52 * GB, upload_cap_bytes: 50 * GB })
    expect(header(w).text()).toContain('104% used')
    const bar = w.get('[role="progressbar"]')
    expect(bar.attributes('aria-valuenow')).toBe('100')
    expect(bar.get('div').attributes('style')).toContain('width: 100%')
  })

  it('shows the disk display with no percent figure when no cap is set', () => {
    for (const cap of [null, undefined]) {
      const w = render({ upload_bytes: 18.4 * GB, upload_cap_bytes: cap })
      const head = header(w)
      expect(head.find('.uppercase').text()).toBe('Storage')
      expect(head.text()).not.toContain('% used')
      expect(head.text()).toContain('free')
      expect(w.find('[role="progressbar"]').exists()).toBe(false)
    }
  })

  it('warns when uploads are nearly at the cap and the disk is roomy', () => {
    // Disk at 10 percent, uploads at 97 percent of the cap.
    const w = render({ total_bytes: 1000, disk_free: 9000, upload_bytes: 97 * GB, upload_cap_bytes: 100 * GB })
    expect(w.text()).toContain('Almost out of space')
    expect(w.get('.font-bold.text-xl').classes()).toContain('text-admin-danger-text')
  })

  it('keeps the disk warning when the disk is nearly full and uploads are under the cap', () => {
    // Disk at 97 percent, uploads at 10 percent of the cap.
    const w = render({ total_bytes: 9700, disk_free: 300, upload_bytes: 10 * GB, upload_cap_bytes: 100 * GB })
    expect(w.text()).toContain('Almost out of space')
    expect(w.get('.font-bold.text-xl').classes()).toContain('text-admin-danger-text')
  })

  it.each(['sm', 'lg'] as const)('shows the disk display at %s with a cap set', (size) => {
    const w = render({ upload_bytes: 18.4 * GB, upload_cap_bytes: 50 * GB }, size)
    // No upload bar: the sm legend and the lg rows name the disk segments.
    expect(w.find('[role="progressbar"]').exists()).toBe(false)
    expect(w.text()).not.toContain('% used')
    expect(w.text()).not.toContain('Uploads')
    expect(w.text()).not.toContain('of 50.0 GB')
  })

  it('keeps the location and type rows with a cap set', async () => {
    const w = render({ upload_bytes: 18.4 * GB, upload_cap_bytes: 50 * GB, db_bytes: 2 * 1024 * 1024 })
    expect(rowText(w, 'Media')).toBe('Media1.0 KB')
    expect(rowText(w, 'Database')).toBe('Database2.0 MB')
    await w.findAll('button').find(b => b.text() === 'By type')!.trigger('click')
    expect(rowText(w, 'Images')).toBe('Images1.0 KB')
  })
})
