// @vitest-environment node
import { expect, it } from 'vitest'
import { pureContracts } from './pure-contracts.mjs'

const registration = 'TypeRegistry.Set("ExtendedOneOf", (schema, value) => true);'
const contract = 'export const Example = OneOf([]);'

it('keeps the registration with its schema and leaves unrelated statements and strings intact', () => {
  const unrelated = "TypeRegistry.Set('Other', other);"
  const description = "const example = '" + registration + "';"
  const generated = pureContracts([unrelated, description, registration, contract].join('\n'))
  expect(generated.startsWith([unrelated, description].join('\n'))).toBe(true)
  expect(generated.lastIndexOf(registration)).toBeGreaterThan(generated.indexOf('/* @__PURE__ */'))
  expect(generated.lastIndexOf(registration)).toBeLessThan(generated.indexOf('OneOf([])'))
})

it.each([
  registration,
  [registration, registration, contract].join('\n'),
  [contract, registration].join('\n'),
  [registration, contract, 'export const Second = OneOf([]);'].join('\n'),
  'TypeRegistry.Set("ExtendedOneOf", handler);\n' + contract,
])('rejects ambiguous or unsupported ExtendedOneOf setup %s', code => {
  expect(() => pureContracts(code)).toThrow(/ExtendedOneOf/)
})
