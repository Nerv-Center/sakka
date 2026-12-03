import { describe, expect, it } from 'vitest'
import type { UploadUsage } from '@/api/types'
import { usageFigure } from './upload-usage'

const usage = (fields: Partial<UploadUsage>): UploadUsage => ({
  used_bytes: 0, allowance_bytes: null, site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null, ...fields,
})

describe('usageFigure', () => {
  it('takes the account allowance first', () => {
    expect(usageFigure(usage({ used_bytes: 5, allowance_bytes: 10, site_used_bytes: 70, site_cap_bytes: 100 })))
      .toEqual({ scope: 'account', used: 5, limit: 10 })
  })

  it('takes the site cap when no allowance applies and the site total is known', () => {
    expect(usageFigure(usage({ used_bytes: 5, site_used_bytes: 70, site_cap_bytes: 100 })))
      .toEqual({ scope: 'site', used: 70, limit: 100 })
    expect(usageFigure(usage({ used_bytes: 5, site_cap_bytes: 100 }))).toBeNull()
  })

  it('gives nothing when neither limit applies', () => {
    expect(usageFigure(usage({ used_bytes: 5, site_used_bytes: 70 }))).toBeNull()
  })
})
