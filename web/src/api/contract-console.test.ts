import { it, expect } from 'vitest'
import { isContractViolation } from './contract-console'

it('matches exactly the [api] validation tag on error-level messages', () => {
  expect(isContractViolation('error', '[api] /x response failed validation — backend shape drift?')).toBe(true)
  expect(isContractViolation('log', '[api] /x response failed validation — backend shape drift?')).toBe(false)
  expect(isContractViolation('error', 'Failed to load resource: the server responded with a status of 401')).toBe(false)
  expect(isContractViolation('error', '[api] /x something else')).toBe(false)
})
