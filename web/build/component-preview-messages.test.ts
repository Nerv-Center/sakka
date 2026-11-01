import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { describe, expect, it } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/components.js'), 'utf8')
const SITE = 'https://site.example'
const ATTACKER = 'https://attacker.example'

function setup({ framed }: { framed: boolean }) {
  const window = new Window({ url: `${SITE}/blogs/example/post/`, settings: { disableIframePageLoading: true } })
  const { document } = window
  const parent = framed ? new Window({ url: `${SITE}/_kanri/` }) : window
  if (framed) window.parent = parent
  const other = new Window({ url: `${ATTACKER}/` })
  document.body.innerHTML = '<div class="sakka-spoiler"><div class="sakka-spoiler-body"><img src="/media/a.png" alt=""></div><span class="sakka-spoiler-button-label">Show</span></div>'
  runInNewContext(source, { window, document, navigator: window.navigator, setInterval: () => 0 })
  const post = (data: unknown, from: Window, origin: string) =>
    window.dispatchEvent(new window.MessageEvent('message', { data, source: from as never, origin }))
  const sendAll = (from: Window, origin: string) => {
    post({ type: 'set-css-var', name: '--from-message', value: 'changed' }, from, origin)
    post({ type: 'set-label-text', text: 'changed' }, from, origin)
    post({ type: 'set-image', src: `${ATTACKER}/changed.png` }, from, origin)
  }
  const state = () => ({
    variable: document.documentElement.style.getPropertyValue('--from-message'),
    label: document.querySelector('.sakka-spoiler-button-label')!.textContent,
    image: document.querySelector('img')!.getAttribute('src'),
  })
  return { window, parent, other, sendAll, state }
}

const UNCHANGED = { variable: '', label: 'Show', image: '/media/a.png' }

describe('component editor preview messages', () => {
  it('ignores a window from another site on a public page', async () => {
    const c = setup({ framed: false })
    try {
      c.sendAll(c.other, ATTACKER)
      expect(c.state()).toEqual(UNCHANGED)
    } finally { await c.window.happyDOM.close() }
  })

  it('ignores a window on the same origin that is not the parent frame', async () => {
    const c = setup({ framed: false })
    try {
      c.sendAll(c.other, SITE)
      expect(c.state()).toEqual(UNCHANGED)
    } finally { await c.window.happyDOM.close() }
  })

  it('ignores a parent frame on another origin', async () => {
    const c = setup({ framed: true })
    try {
      c.sendAll(c.parent, ATTACKER)
      expect(c.state()).toEqual(UNCHANGED)
    } finally { await c.window.happyDOM.close() }
  })

  it('ignores another window when framed by the same origin', async () => {
    const c = setup({ framed: true })
    try {
      c.sendAll(c.other, SITE)
      expect(c.state()).toEqual(UNCHANGED)
    } finally { await c.window.happyDOM.close() }
  })

  it('applies a message from the parent frame on the same origin', async () => {
    const c = setup({ framed: true })
    try {
      c.sendAll(c.parent, SITE)
      expect(c.state()).toEqual({ variable: 'changed', label: 'changed', image: `${ATTACKER}/changed.png` })
    } finally { await c.window.happyDOM.close() }
  })
})
