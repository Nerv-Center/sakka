import { config, mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { UploadAllowance } from '@/api/types'
import UploadUsageCell from './UploadUsageCell.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const MB = 1024 ** 2
const GB = 1024 ** 3

function cell(usedBytes: number, allowance: UploadAllowance, opts: { role?: string, defaultBytes?: number | null } = {}) {
  return mount(UploadUsageCell, {
    props: {
      usedBytes,
      allowance,
      role: opts.role ?? 'user',
      defaultAllowanceBytes: opts.defaultBytes ?? null,
    },
  })
}

/** The cell's text lines, top to bottom. */
const lines = (w: ReturnType<typeof cell>) =>
  Array.from((w.element as Element).children).map(el => el.textContent?.trim() ?? '').filter(Boolean)

describe('UploadUsageCell', () => {
  it('shows used of allowance with a bar for an account allowance', () => {
    const w = cell(1.2 * GB, { kind: 'bytes', bytes: 2 * GB })
    expect(w.text()).toContain('1.2 GB of 2.0 GB')
    const bar = w.get('[role="progressbar"]')
    expect(bar.attributes('aria-valuenow')).toBe('60')
    expect(bar.find('.bg-admin-warning').exists()).toBe(false)
    expect(bar.find('.bg-admin-accent').exists()).toBe(true)
  })

  it('rounds the used figure down in used of allowance, and a size alone as usual', () => {
    expect(cell(2093796557, { kind: 'bytes', bytes: 2 * GB }).text()).toContain('1.9 GB of 2.0 GB')
    expect(lines(cell(2093796557, { kind: 'none', bytes: null }))).toEqual(['2.0 GB', 'No limit'])
  })

  it('uses the site default allowance when the account has none of its own', () => {
    const w = cell(1.2 * GB, { kind: 'default', bytes: null }, { defaultBytes: 2 * GB })
    expect(w.text()).toContain('1.2 GB of 2.0 GB')
    expect(w.find('[role="progressbar"]').exists()).toBe(true)
  })

  it('turns the bar to the warning colour from 95 percent', () => {
    const below = cell(0.94 * 2 * GB, { kind: 'bytes', bytes: 2 * GB })
    expect(below.find('.bg-admin-warning').exists()).toBe(false)
    const at = cell(0.95 * 2 * GB, { kind: 'bytes', bytes: 2 * GB })
    expect(at.get('[role="progressbar"]').find('.bg-admin-warning').exists()).toBe(true)
  })

  it('caps the bar at 100 percent when usage is over the allowance', () => {
    const w = cell(3 * GB, { kind: 'bytes', bytes: 2 * GB })
    expect(w.get('[role="progressbar"]').attributes('aria-valuenow')).toBe('100')
  })

  it('shows the size and a muted No limit for an account with no limit', () => {
    const w = cell(640 * MB, { kind: 'none', bytes: null }, { defaultBytes: 2 * GB })
    expect(lines(w)).toEqual(['640.0 MB', 'No limit'])
    expect(w.get('.text-admin-muted').text()).toBe('No limit')
    expect(w.find('[role="progressbar"]').exists()).toBe(false)
  })

  it('shows the size and Admin for an admin, whatever allowance is stored', () => {
    const w = cell(3.1 * GB, { kind: 'bytes', bytes: 2 * GB }, { role: 'admin' })
    expect(lines(w)).toEqual(['3.1 GB', 'Admin'])
    expect(w.get('.text-admin-muted').text()).toBe('Admin')
    expect(w.find('[role="progressbar"]').exists()).toBe(false)
  })

  it('shows the size alone when no allowance applies', () => {
    for (const defaultBytes of [null, 0]) {
      const w = cell(640 * MB, { kind: 'default', bytes: null }, { defaultBytes })
      expect(lines(w)).toEqual(['640.0 MB'])
      expect(w.find('[role="progressbar"]').exists()).toBe(false)
    }
  })

  it('shows 0 B for an empty account', () => {
    const w = cell(0, { kind: 'default', bytes: null })
    expect(lines(w)).toEqual(['0 B'])
  })
})
