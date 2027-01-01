import { describe, expect, it } from 'vitest'
import { logsQuery } from './logs'

describe('logsQuery', () => {
  it('asks for totals on the first request and sends nothing else', () => {
    expect(logsQuery({ days: 7, order: 'desc', totals: true })).toBe('?days=7&order=desc&totals=1')
  })

  it('sends the list and cursor of a later page', () => {
    expect(logsQuery({ list: 'L', cursor: 'C', days: 30, order: 'asc' })).toBe('?list=L&cursor=C&days=30&order=asc')
  })

  it('sends filters only when set and trims the search', () => {
    expect(logsQuery({ days: 7, order: 'desc', severities: [], q: '  ' })).toBe('?days=7&order=desc')
    expect(logsQuery({ days: 7, order: 'desc', category: 'honeypot', severities: ['error', 'notice'], q: ' tor ' }))
      .toBe('?days=7&category=honeypot&severity=error%2Cnotice&q=tor&order=desc')
  })
})
