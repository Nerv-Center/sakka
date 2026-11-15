import { test, expect } from '@playwright/test'
import { deflateSync } from 'node:zlib'
import { documentFixture, postFixture } from '../src/composables/visual-post/test-fixtures'
import { createDocumentStore, reloadStored, routeEditorApi, startFixtureServer, type DocumentStore } from './support/visual-writing'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); await routeEditorApi(page, store) })

/** A solid PNG of the given size, built here so the spec needs no binary fixture. */
function png(width: number, height: number): Buffer {
  const table = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0 })
  const crc = (bytes: Buffer) => { let c = 0xffffffff; for (const byte of bytes) c = table[(c ^ byte) & 0xff]! ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0 }
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]), length = Buffer.alloc(4), sum = Buffer.alloc(4)
    length.writeUInt32BE(data.length); sum.writeUInt32BE(crc(body))
    return Buffer.concat([length, body, sum])
  }
  const header = Buffer.alloc(13); header.writeUInt32BE(width, 0); header.writeUInt32BE(height, 4); header[8] = 8; header[9] = 2
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(width * 3, 0x80)])
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', header), chunk('IDAT', deflateSync(Buffer.concat(Array.from({ length: height }, () => row)))), chunk('IEND', Buffer.alloc(0))])
}
/** A 0.2 s, 64x36 solid-colour VP8 WebM, made with ffmpeg -f lavfi -i color=c=0x4a6fa5:s=64x36:d=0.2:r=5 -c:v libvpx -b:v 20k -an */
const webm = Buffer.from('GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQJChYECGFOAZwEAAAAAAAIPEU2bdLpNu4tTq4QVSalmU6yBoU27i1OrhBZUrmtTrIHWTbuMU6uEElTDZ1OsggEyTbuMU6uEHFO7a1OsggH57AEAAAAAAABZAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmsCrXsYMPQkBNgIxMYXZmNjMuMS4xMDJXQYxMYXZmNjMuMS4xMDJEiYhAaQAAAAAAABZUrmvXrgEAAAAAAABO14EBc8WIzTUQK83VYJacgQAitZyDdW5kiIEAhoVWX1ZQOIOBASPjg4QL68IA4JCwgUC6gSSagQJVsIRVuYEBVe6BAOwBAAAAAAAAAgAAElTDZ/pzc59jwIBnyJlFo4dFTkNPREVSRIeMTGF2ZjYzLjEuMTAyc3PVY8CLY8WIzTUQK83VYJZnyKBFo4dFTkNPREVSRIeTTGF2YzYzLjEuMTAyIGxpYnZweGfIoUWjiERVUkFUSU9ORIeTMDA6MDA6MDAuMjAwMDAwMDAwAB9DtnXD54EAo76BAACAkAMAnQEqQAAkAABHCIWFiIWEiAICAnWqA/gD+AIHO3nizzMeXgD+9Vi//ucAqQ2f46//poowpj7aABxTu2uRu4+zgQC3iveBAfGCAbHwgQM=', 'base64')

const body = [
  '#import "sakka.typ": media, youtube, spoiler',
  'The east wing.',
  '#media("blog/wing.png", alt: "The east wing", width: 50%, align: center, caption: [The east wing at dusk])',
  '#media("blog/walk.webm")',
  '#youtube("https://youtu.be/abc123")',
  '#image("karens-prison-1.png")',
  'The night shift.',
  '#spoiler[Both guards were in the stairwell.]',
].join('\n\n')

test('shows an image, a video, a YouTube frame and Typst boxes', async ({ page }) => {
  const hosts: string[] = []
  page.on('request', request => hosts.push(new URL(request.url()).hostname))
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  const video = webm
  store.record(postFixture(documentFixture(body)))
  store.media = [
    { filename: 'blog/wing.png', url: '/media/blog/wing.png', size: 100, content_type: 'image/png', is_private: false },
    { filename: 'blog/walk.webm', url: '/media/blog/walk.webm', size: video.length, content_type: 'video/webm', is_private: false },
  ]
  await page.route('**/media/blog/wing.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await page.route('**/media/blog/walk.webm', route => route.fulfill({ body: video, contentType: 'video/webm' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })

  const image = editor.getByRole('img', { name: 'The east wing', exact: true })
  await expect(image).toBeVisible()
  const column = (await editor.boundingBox())!, picture = (await image.boundingBox())!
  expect(Math.abs(picture.width - column.width / 2)).toBeLessThan(2)
  expect(Math.abs(picture.x - column.x - column.width / 4)).toBeLessThan(2)
  expect(Math.abs(picture.height - picture.width * 200 / 320)).toBeLessThan(2)
  await expect(editor.locator('figure.visual-media figcaption')).toHaveText(['The east wing at dusk'])

  const frame = editor.locator('figure.visual-media[data-kind="video"] video')
  await expect(frame).toBeVisible()
  expect(await frame.evaluate((element: HTMLVideoElement) => ({ preload: element.preload, muted: element.muted, controls: element.controls, autoplay: element.autoplay, width: element.videoWidth })))
    .toEqual({ preload: 'metadata', muted: true, controls: false, autoplay: false, width: 64 })
  await expect(editor.locator('figure.visual-media[data-kind="video"] .i-carbon-play-filled-alt')).toBeVisible()
  await frame.click()
  expect(await frame.evaluate((element: HTMLVideoElement) => element.paused)).toBe(true)
  await expect(editor.locator('figure.visual-media[data-kind="video"]')).toHaveClass(/ProseMirror-selectednode/)

  const youtube = editor.getByRole('img', { name: 'YouTube video: https://youtu.be/abc123' })
  await expect(youtube).toBeVisible()
  await expect(youtube.locator('.visual-youtube-title')).toHaveText('https://youtu.be/abc123')
  await expect(youtube.locator('.visual-youtube-name')).toHaveText('YouTube')
  const youtubeBox = (await youtube.boundingBox())!
  expect(Math.abs(youtubeBox.height - youtubeBox.width * 9 / 16)).toBeLessThan(2)

  // The import, `#image` and `#spoiler` stay Typst boxes; the paragraph between the last two keeps them apart.
  await expect(editor.locator('.visual-opaque-block')).toHaveCount(3)
  await expect(editor.locator('p')).toHaveText(['The east wing.', 'The night shift.'])
  await expect(editor.locator('img')).toHaveCount(1)
  await expect(editor.locator('figure.visual-media')).toHaveCount(3)
  expect(store.saves).toEqual([])
  expect(hosts.filter(host => /(^|\.)(youtube\.com|youtu\.be|ytimg\.com|googlevideo\.com|youtube-nocookie\.com)$/.test(host))).toEqual([])
})

test('typing next to an image keeps the picture', async ({ page }) => {
  let requests = 0
  store.record(postFixture(documentFixture('#import "sakka.typ": media\n\nBefore.\n\n#media("blog/wing.png", alt: "The east wing", width: 50%)\n\nAfter.')))
  store.media = [{ filename: 'blog/wing.png', url: '/media/blog/wing.png', size: 100, content_type: 'image/png', is_private: false }]
  await page.route('**/media/blog/wing.png', route => { requests++; return route.fulfill({ body: png(320, 200), contentType: 'image/png' }) })
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  const image = editor.getByRole('img', { name: 'The east wing', exact: true })
  await expect(image).toBeVisible()
  const before = await image.elementHandle()
  for (const [text, typed] of [['Before.', 'abc'], ['After.', 'xyz']] as const) {
    await editor.locator('p', { hasText: text }).click()
    await page.keyboard.press('End')
    await page.keyboard.type(typed)
  }
  await expect(editor.locator('p')).toHaveText(['Before.abc', 'After.xyz'])
  await expect(image).toBeVisible()
  expect(await page.evaluate(element => element === document.querySelector('figure.visual-media img') && element!.isConnected, before)).toBe(true)
  expect(requests).toBe(1)
})
