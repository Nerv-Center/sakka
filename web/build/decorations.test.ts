import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { expect, it } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/decorations.js'), 'utf8')

// A wallpaper url sits in a quoted CSS string, so a media name with an
// apostrophe or parentheses keeps working and can't end the url() early.
it('puts a wallpaper url into a quoted CSS string', () => {
  const window = new Window({ url: 'http://localhost/' })
  const { document } = window
  document.body.innerHTML = '<div class="page-bg"></div><main></main>'
  const url = "/media/Bob's%20banner(1).png"
  Object.assign(window, { __sakka_deco_layers: { default: [{ placement: 'wallpaper', visible: true, url }] } })
  // Record the value the script sets; happy-dom's CSS parser drops a url with
  // an apostrophe or parentheses even when quoted, which browsers accept.
  const assigned: string[] = []
  Object.defineProperty(window.CSSStyleDeclaration.prototype, 'backgroundImage', {
    configurable: true,
    set(value: string) { assigned.push(value) },
    get() { return assigned.at(-1) ?? '' },
  })

  runInNewContext(source, { window, document })

  expect(document.querySelector('.sakka-deco-wallpaper')).not.toBeNull()
  expect(assigned).toEqual([`url("${url}")`])
})
