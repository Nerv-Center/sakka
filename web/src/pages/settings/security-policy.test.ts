import { describe, expect, it } from 'vitest'
import { lowersProtection, normalizeUserId, parseMacConfig, buildMacConfig, type ZonePolicy, type ZonePolicies } from './security-policy'

describe('lowersProtection', () => {
  const policy = (allowed: boolean, mfa: ZonePolicy['mfa']): ZonePolicy => ({ allowed, mfa })

  it.each([
    ['newly allowed', policy(false, 'required'), policy(true, 'required'), true],
    ['required to optional', policy(true, 'required'), policy(true, 'optional'), true],
    ['required to exempt', policy(true, 'required'), policy(true, 'exempt'), true],
    ['optional to required', policy(true, 'optional'), policy(true, 'required'), false],
    ['optional to exempt', policy(true, 'optional'), policy(true, 'exempt'), true],
    ['newly blocked', policy(true, 'optional'), policy(false, 'optional'), false],
  ])('%s => %s', (_name, before, after, expected) => {
    expect(lowersProtection(before, after)).toBe(expected)
  })
})

describe('MAC policy serialization', () => {
  const zones = (wanAllowed: boolean): ZonePolicies => ({
    local: { allowed: true, mfa: 'exempt' },
    lan: { allowed: false, mfa: 'optional' },
    wan: { allowed: wanAllowed, mfa: 'required' },
  })

  it.each(['{bad', 'null', '[]', '{"roles":[]}', '{"roles":{"admin":{"wan":{"mfa":"bad"}}}}'])('rejects an unreadable policy instead of presenting defaults: %s', raw => {
    expect(() => parseMacConfig(raw)).toThrow()
  })

  it('normalizes missing zone fields to the server defaults', () => {
    expect(parseMacConfig('{"roles":{"admin":{"local":{"mfa":"required"}}}}').roles.admin).toEqual({
      local: { allowed: true, mfa: 'required' },
      lan: { allowed: true, mfa: 'optional' },
      wan: { allowed: true, mfa: 'optional' },
    })
  })

  it('builds a detached whole-blob snapshot for roles and users', () => {
    const roles = { admin: zones(false) }
    const users = [{ userId: ' 42 ', policies: zones(true) }]
    const built = buildMacConfig(roles, users)
    expect(built).toEqual({ roles: { admin: zones(false) }, users: { 42: zones(true) } })
    roles.admin!.wan.allowed = true
    expect(built.roles.admin!.wan.allowed).toBe(false)
  })

  it.each([
    ['42', '42'],
    [' 0042 ', '42'],
    ['0', null],
    ['-1', null],
    ['alice', null],
    [String(Number.MAX_SAFE_INTEGER + 1), null],
  ])('normalizes backend-compatible user id %s', (input, expected) => {
    expect(normalizeUserId(input)).toBe(expected)
  })
})
