import { expect, it } from 'vitest'
import { visibilityKey } from './visibility-name'

it('names the three visibilities and nothing else', () => {
  expect(['public', 'unlisted', 'private'].map(visibilityKey)).toEqual(['settings.public', 'settings.unlisted', 'settings.private'])
  for (const value of ['', 'Public', 'friends', 'constructor', 'toString', '__proto__']) expect(visibilityKey(value), value).toBeUndefined()
})
