/** True for the api client's contract-validation console lines (see
 *  validate.ts reportMismatch — the '[api]' tag + 'failed validation'
 *  phrase are the stable contract). Deliberately narrow: unrelated console
 *  noise (network 401s, app errors) must not trip the suite-wide e2e
 *  assertion. */
export function isContractViolation(type: string, text: string): boolean {
  return type === 'error' && text.includes('[api]') && text.includes('failed validation')
}
