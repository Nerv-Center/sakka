import { test, expect, type Locator, type Page } from '@playwright/test'
import { deflateSync } from 'node:zlib'
import { documentFixture, postFixture } from '../src/composables/visual-post/test-fixtures'
import { createDocumentStore, reloadStored, routeEditorApi, savedBody, startFixtureServer, type DocumentStore } from './support/visual-writing'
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
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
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

  // `#image` and `#spoiler` stay Typst boxes; the paragraph between them keeps them apart. The import is not drawn.
  await expect(editor.locator('.visual-opaque-block')).toHaveCount(2)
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

test('inserts an image from the library at the caret', async ({ page }) => {
  store.record(postFixture(documentFixture('Text more')))
  store.media = [
    { filename: 'blog/wing.png', url: '/media/blog/wing.png', size: 2048, content_type: 'image/png', is_private: false },
    { filename: 'blog/cat.png', url: '/media/blog/cat.png', size: 1_500_000, content_type: 'image/png', is_private: false },
  ]
  await page.route('**/media/blog/*.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'Text more' }).click()
  await page.keyboard.press('Home')
  for (let step = 0; step < 'Text '.length; step++) await page.keyboard.press('ArrowRight')
  await page.getByRole('button', { name: 'Image', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert image' })
  await expect(dialog.getByRole('radio', { name: 'All media (2)' })).toBeChecked()
  await expect(dialog.getByRole('radio', { name: 'This post (0)' })).toBeVisible()
  const insert = dialog.getByRole('button', { name: 'Insert', exact: true })
  await expect(insert).toBeDisabled()
  const card = dialog.locator('.image-card', { hasText: 'cat.png' })
  await expect(card).toContainText('1.5 MB')
  await card.click()
  await expect(card).toHaveAttribute('aria-pressed', 'true')
  await insert.click()
  await expect(dialog).toBeHidden()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(editor.locator('p')).toHaveText(['Text', 'more'])
  await expect(editor).toBeEditable({ timeout: 15_000 })
  // The caret is right after the picture: typing goes before "more".
  await page.keyboard.type('x')
  await expect(editor.locator('p')).toHaveText(['Text', 'xmore'])
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nText \n\n#media("blog/cat.png")\n\nxmore')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  expect(await editor.locator('figure.visual-media img').evaluate((element: HTMLImageElement) => element.naturalWidth)).toBe(320)
})

test('inserts an image at the end of a post and keeps writing below it', async ({ page }) => {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  store.media = [{ filename: 'blog/cat.png', url: '/media/blog/cat.png', size: 2048, content_type: 'image/png', is_private: false }]
  await page.route('**/media/blog/cat.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'Second' }).click()
  await page.keyboard.press('End')
  await page.getByRole('button', { name: 'Image', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert image' })
  await dialog.locator('.image-card', { hasText: 'cat.png' }).click()
  await dialog.getByRole('button', { name: 'Insert', exact: true }).click()
  await expect(dialog).toBeHidden()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(editor).toBeEditable({ timeout: 15_000 })
  await page.keyboard.type('x')
  await expect(editor.locator('p')).toHaveText(['First', 'Second', 'x'])
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirst\n\nSecond\n\n#media("blog/cat.png")\n\nx')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(editor.locator('p')).toHaveText(['First', 'Second', 'x'])
})

test('uploads an image from the dialog and inserts it', async ({ page }) => {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  const sent: string[] = []
  await page.route('**/api/media', async route => {
    if (route.request().method() !== 'POST') { await route.fallback(); return }
    sent.push(/filename="([^"]*)"/.exec(route.request().postDataBuffer()?.toString('latin1') ?? '')?.[1] ?? '')
    store.media.push({ filename: 'blog/new.png', url: '/media/blog/new.png', size: 4096, content_type: 'image/png', is_private: false })
    await route.fulfill({ json: [{ name: 'blog/new.png', size: 4096, url: '/media/blog/new.png' }] })
  })
  await page.route('**/media/blog/new.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('End')
  await page.getByRole('button', { name: 'Image', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert image' })
  await expect(dialog.getByText('No images in this space yet.')).toBeVisible()
  const chooser = page.waitForEvent('filechooser')
  await dialog.getByRole('button', { name: 'Upload' }).click()
  await (await chooser).setFiles({ name: 'new.png', mimeType: 'image/png', buffer: png(40, 30) })
  const card = dialog.locator('.image-card', { hasText: 'new.png' })
  await expect(card).toHaveAttribute('aria-pressed', 'true')
  expect(sent).toEqual(['new.png'])
  await dialog.getByRole('button', { name: 'Insert', exact: true }).click()
  await expect(dialog).toBeHidden()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(editor).toBeEditable({ timeout: 15_000 })
  // The caret is right after the picture: typing goes before "Second".
  await page.keyboard.type('x')
  await expect(editor.locator('p')).toHaveText(['First', 'xSecond'])
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("blog/new.png")\n\nxSecond')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
})

test('keeps the picture panel inside the editor area at 1280 px', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 })
  store.record(postFixture(documentFixture('First')))
  store.media = [{ filename: 'blog/cat.png', url: '/media/blog/cat.png', size: 2048, content_type: 'image/png', is_private: false }]
  await page.route('**/media/blog/cat.png', route => route.fulfill({ body: png(1600, 900), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('End')
  await page.getByRole('button', { name: 'Image', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert image' })
  await dialog.locator('.image-card', { hasText: 'cat.png' }).click()
  await dialog.getByRole('button', { name: 'Insert', exact: true }).click()
  await expect(dialog).toBeHidden()
  await editor.locator('figure.visual-media img').click()
  const controls = page.getByRole('group', { name: 'cat.png' })
  await expect(controls).toBeVisible()
  const area = (await page.locator('.editor-scroll').boundingBox())!, panel = (await controls.boundingBox())!
  expect(panel.x).toBeGreaterThanOrEqual(area.x + 16)
})

const wing = { filename: 'blog/wing.png', url: '/media/blog/wing.png', size: 2048, content_type: 'image/png', is_private: false }
/** Opens a stored post with the body `text` and wing.png and cat.png in the library, and selects its picture. */
async function selectPicture(page: Page, text: string) {
  store.record(postFixture(documentFixture(text)))
  store.media = [wing, { ...wing, filename: 'blog/cat.png', url: '/media/blog/cat.png' }]
  await page.route('**/media/blog/*.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('figure.visual-media img').click()
  await expect(editor.locator('figure.visual-media')).toHaveClass(/ProseMirror-selectednode/)
  return { editor, controls: page.getByRole('group', { name: 'wing.png' }) }
}

test('centres, resizes and captions an image', async ({ page }) => {
  const { editor, controls } = await selectPicture(page, '#import "sakka.typ": media\n\nBefore.\n\n#media("blog/wing.png", alt: "The east wing")\n\nAfter.')
  await expect(controls.getByRole('radio', { name: 'Left' })).toBeChecked()
  await controls.getByRole('radio', { name: 'Centre' }).click()
  await expect(controls.getByRole('radio', { name: 'Centre' })).toBeChecked()
  await controls.locator('input[type="range"]').fill('50')
  await expect(editor.locator('.visual-media-frame')).toHaveAttribute('style', /width: 50%/)
  await controls.getByLabel('Caption').fill('The east wing at dusk')
  await controls.getByLabel('Caption').press('Enter')
  await expect(editor.locator('figure.visual-media figcaption')).toHaveText('The east wing at dusk')
  // Each change came back from the parse with the picture still selected.
  await expect(editor.locator('figure.visual-media')).toHaveClass(/ProseMirror-selectednode/)
  await expect(controls).toBeVisible()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nBefore.\n\n#media("blog/wing.png", alt: "The east wing", align: "center", width: 50%, caption: [The east wing at dusk])\n\nAfter.')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media figcaption')).toHaveText('The east wing at dusk')
  const column = (await editor.boundingBox())!, picture = (await editor.locator('figure.visual-media img').boundingBox())!
  expect(Math.abs(picture.width - column.width / 2)).toBeLessThan(2)
  expect(Math.abs(picture.x - column.x - column.width / 4)).toBeLessThan(2)
})

test('Replace swaps only the file name', async ({ page }) => {
  const text = '#import "sakka.typ": media\n\nBefore.\n\n#media("blog/wing.png", alt: "The east wing", width: 50%, align: center, caption: [The east wing at dusk])\n\nAfter.'
  const { editor, controls } = await selectPicture(page, text)
  await controls.getByRole('button', { name: 'Replace' }).click()
  const dialog = page.getByRole('dialog', { name: 'Replace image' })
  await dialog.locator('.image-card', { hasText: 'cat.png' }).click()
  await dialog.getByRole('button', { name: 'Replace', exact: true }).click()
  await expect(dialog).toBeHidden()
  await expect(editor.locator('figure.visual-media img')).toHaveAttribute('src', /cat\.png$/)
  await expect(page.getByRole('group', { name: 'cat.png' })).toBeVisible()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe(text.replace('blog/wing.png', 'blog/cat.png'))
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toHaveAttribute('src', /cat\.png$/)
  await expect(editor.locator('figure.visual-media figcaption')).toHaveText('The east wing at dusk')
})

test('the sakka.typ import stays out of the writing view through edits around it', async ({ page }) => {
  type FixtureWindow = Window & { managedFixture: { snapshot(): { document: { body: string } } | undefined } }
  const current = () => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)
  const imported = '#import "sakka.typ": media'
  store.record(postFixture(documentFixture('First\n\nSecond')))
  store.media = [{ filename: 'blog/cat.png', url: '/media/blog/cat.png', size: 2048, content_type: 'image/png', is_private: false }]
  await page.route('**/media/blog/cat.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' }), boxes = editor.locator('[data-source-opaque]')
  await editor.locator('p', { hasText: 'Second' }).click(); await page.keyboard.press('End')
  await page.getByRole('button', { name: 'Image', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert image' })
  await dialog.locator('.image-card', { hasText: 'cat.png' }).click()
  await dialog.getByRole('button', { name: 'Insert', exact: true }).click()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(boxes).toHaveCount(0)
  const withPicture = `${imported}\n\nFirst\n\nSecond\n\n#media("blog/cat.png")\n\n`
  await expect.poll(current).toBe(withPicture)
  // Undo takes the picture and its import out together; Redo brings both back.
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(current).toBe('First\n\nSecond')
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  await expect.poll(current).toBe(withPicture)
  await expect(boxes).toHaveCount(0)
  // Typing at the very start writes after the import; Backspace there changes nothing.
  const typed = `${imported}\n\nA First\n\nSecond\n\n#media("blog/cat.png")\n\n`
  await editor.locator('p', { hasText: 'First' }).click(); await page.keyboard.press('Control+Home'); await page.keyboard.type('A ')
  await expect.poll(current).toBe(typed)
  // The key typed after Backspace is handled after it, so its arrival shows Backspace has been handled too.
  await page.keyboard.press('Control+Home'); await page.keyboard.press('Backspace'); await page.keyboard.type('B')
  await expect.poll(current).toBe(typed.replace('A First', 'BA First'))
  await page.keyboard.press('Backspace')
  await expect.poll(current).toBe(typed)
  // Select all and Delete removes the content and keeps the import; text typed then goes after it.
  await page.keyboard.press('Control+a'); await page.keyboard.press('Delete')
  await expect.poll(current).toMatch(/^#import "sakka\.typ": media\s*$/)
  await expect(editor.locator('figure.visual-media')).toHaveCount(0)
  await expect(boxes).toHaveCount(0)
  await page.keyboard.type('New')
  await expect.poll(current).toBe(`${imported}\n\nNew`)
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Typst source', exact: true })).toContainText(imported)
})

test('fast typing into a post holding only the sakka.typ import keeps every key', async ({ page }) => {
  type FixtureWindow = Window & { managedFixture: { snapshot(): { document: { body: string } } | undefined } }
  const current = () => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)
  const imported = '#import "sakka.typ": media'
  store.record(postFixture(documentFixture(imported)))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p').click()
  await page.keyboard.type('Harbour notes')
  await expect.poll(current).toBe(`${imported}\n\nHarbour notes`)
  await expect(editor.locator('p')).toHaveText('Harbour notes')
})

test('Remove deletes the image block', async ({ page }) => {
  const { editor, controls } = await selectPicture(page, '#import "sakka.typ": media\n\nBefore.\n\n#media("blog/wing.png", alt: "The east wing")\n\nAfter.')
  await controls.getByRole('button', { name: 'Remove' }).click()
  await expect(editor.locator('figure.visual-media')).toHaveCount(0)
  await expect(controls).toBeHidden()
  await expect(editor.locator('p')).toHaveText(['Before.', 'After.'])
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nBefore.\n\nAfter.')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media')).toHaveCount(0)
  await expect(editor.locator('p')).toHaveText(['Before.', 'After.'])
})

/** Drags a file named `name` over the upper half of `target` and, unless `drop` is false, drops it there. */
async function dropFile(page: Page, target: Locator, name: string, drop = true) {
  const dataTransfer = await page.evaluateHandle(({ bytes, name }) => {
    const transfer = new DataTransfer()
    transfer.items.add(new File([new Uint8Array(bytes)], name, { type: 'image/png' }))
    return transfer
  }, { bytes: [...png(40, 30)], name })
  const box = (await target.boundingBox())!, at = { clientX: box.x + 10, clientY: box.y + 3 }
  await target.dispatchEvent('dragenter', { dataTransfer, ...at })
  await target.dispatchEvent('dragover', { dataTransfer, ...at })
  if (drop) await target.dispatchEvent('drop', { dataTransfer, ...at })
}
async function openUploadPost(page: Page) {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  await page.route('**/media/blog/*.png', route => route.fulfill({ body: png(320, 200), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  return page.getByRole('textbox', { name: 'Document body' })
}

test('dropping an image shows progress and inserts it', async ({ page }) => {
  const editor = await openUploadPost(page)
  const second = editor.locator('p', { hasText: 'Second' })
  await dropFile(page, second, 'cat.png', false)
  const line = editor.locator('.visual-drop-line')
  await expect(line).toHaveText('Drop to upload')
  expect(await line.evaluate(element => [element.previousElementSibling?.textContent, element.nextElementSibling?.textContent])).toEqual(['First', 'Second'])
  await dropFile(page, second, 'cat.png')
  await expect(line).toHaveCount(0)
  const placeholder = editor.getByRole('status')
  await expect(placeholder).toContainText('cat.png')
  await expect(placeholder.getByRole('progressbar', { name: 'cat.png' })).toBeVisible()
  await expect(placeholder).toContainText('%')
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(placeholder).toHaveCount(0)
  await expect(editor.locator('p')).toHaveText(['First', 'Second'])
  expect(store.uploads.map(upload => upload.name)).toEqual(['cat.png'])
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("blog/cat.png")\n\nSecond')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(editor.locator('p')).toHaveText(['First', 'Second'])
})

test('a failed upload shows the reason and Retry succeeds', async ({ page }) => {
  store.failNextUpload = { status: 413, error: 'too large' }
  const editor = await openUploadPost(page)
  await dropFile(page, editor.locator('p', { hasText: 'Second' }), 'cat.png')
  const failed = editor.getByRole('alert')
  await expect(failed).toContainText('cat.png')
  await expect(failed).toContainText('Upload failed: the file is too large.')
  await failed.getByRole('button', { name: 'Retry' }).click()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  await expect(failed).toHaveCount(0)
  expect(store.uploads.map(upload => upload.name)).toEqual(['cat.png', 'cat.png'])
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("blog/cat.png")\n\nSecond')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
})

test('a pasted screenshot is named after the post', async ({ page }) => {
  const editor = await openUploadPost(page)
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('End')
  await editor.evaluate((element, bytes) => {
    const transfer = new DataTransfer()
    transfer.items.add(new File([new Uint8Array(bytes)], 'image.png', { type: 'image/png' }))
    element.dispatchEvent(new ClipboardEvent('paste', { clipboardData: transfer, bubbles: true, cancelable: true }))
  }, [...png(40, 30)])
  await expect(editor.getByRole('status')).toBeVisible()
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
  expect(store.uploads[0]!.name).toBe('a-story-1.png')
  // The caret stayed in the paragraph it was in.
  await page.keyboard.type('x')
  await expect(editor.locator('p')).toHaveText(['Firstx', 'Second'])
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirstx\n\n#media("blog/a-story-1.png")\n\nSecond')
  await reloadStored(page, baseURL)
  await expect(editor.locator('figure.visual-media img')).toBeVisible()
})

async function openVideoDialog(page: Page) {
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('End')
  await page.getByRole('button', { name: 'Insert', exact: true }).click()
  await page.getByRole('button', { name: 'Video', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert video' })
  await expect(dialog).toBeVisible()
  return { editor, dialog }
}

test('inserts a YouTube video from a link', async ({ page }) => {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  const link = 'https://www.youtube.com/watch?v=q8Hn3eWx2Lk'
  await page.route('https://i.ytimg.com/**', route => route.fulfill({ body: png(320, 180), contentType: 'image/png' }))
  await reloadStored(page, baseURL)
  const { editor, dialog } = await openVideoDialog(page)
  const insert = dialog.getByRole('button', { name: 'Insert', exact: true })
  await expect(insert).toBeDisabled()
  await dialog.getByLabel('Video link').fill('https://videos.example.org/v/8812')
  await expect(dialog.getByRole('alert')).toHaveText('This site is not supported. Use a YouTube link or upload a video file.')
  await expect(insert).toBeDisabled()
  await dialog.getByLabel('Video link').fill(link)
  await expect(dialog.getByRole('alert')).toHaveCount(0)
  await expect(dialog.locator('.video-preview img')).toHaveAttribute('src', 'https://i.ytimg.com/vi/q8Hn3eWx2Lk/mqdefault.jpg')
  await expect(dialog.locator('.video-preview')).toContainText('YouTube')
  await insert.click()
  await expect(dialog).toBeHidden()
  await expect(editor.getByRole('img', { name: `YouTube video: ${link}` })).toBeVisible()
  await expect(editor).toBeEditable({ timeout: 15_000 })
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe(`#import "sakka.typ": youtube\n\nFirst\n\n#youtube("${link}")\n\nSecond`)
  await reloadStored(page, baseURL)
  await expect(page.getByRole('textbox', { name: 'Document body' }).getByRole('img', { name: `YouTube video: ${link}` })).toBeVisible()
})

test('uploads a video file and inserts it', async ({ page }) => {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  await page.route('**/media/blog/clip.webm', route => route.fulfill({ body: webm, contentType: 'video/webm' }))
  await reloadStored(page, baseURL)
  const { editor, dialog } = await openVideoDialog(page)
  const chooser = page.waitForEvent('filechooser')
  await dialog.getByRole('button', { name: 'Upload file' }).click()
  await (await chooser).setFiles({ name: 'clip.webm', mimeType: 'video/webm', buffer: webm })
  await expect(dialog.locator('.file-row')).toContainText('clip.webm')
  await dialog.getByRole('button', { name: 'Insert', exact: true }).click()
  await expect(dialog).toBeHidden()
  await expect(editor.getByRole('status')).toContainText('clip.webm')
  await expect(editor.locator('figure.visual-media[data-kind="video"] video')).toBeVisible()
  await expect(editor.getByRole('status')).toHaveCount(0)
  expect(store.uploads.map(upload => upload.name)).toEqual(['clip.webm'])
  await editor.locator('p', { hasText: 'First' }).click()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("blog/clip.webm")\n\nSecond')
  await reloadStored(page, baseURL)
  await expect(page.getByRole('textbox', { name: 'Document body' }).locator('figure.visual-media[data-kind="video"] video')).toBeVisible()
})

test('adds a video file after the block where the writer just typed', async ({ page }) => {
  store.record(postFixture(documentFixture('First\n\nSecond')))
  await page.route('**/media/blog/clip.webm', route => route.fulfill({ body: webm, contentType: 'video/webm' }))
  await reloadStored(page, baseURL)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await editor.locator('p', { hasText: 'Second' }).click()
  await page.keyboard.press('End')
  await page.keyboard.type('x')
  await page.getByRole('button', { name: 'Insert', exact: true }).click()
  await page.getByRole('button', { name: 'Video', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Insert video' })
  const chooser = page.waitForEvent('filechooser')
  await dialog.getByRole('button', { name: 'Upload file' }).click()
  await (await chooser).setFiles({ name: 'clip.webm', mimeType: 'video/webm', buffer: webm })
  // Focus moves to Insert, so Enter inserts the chosen file.
  await expect(dialog.getByRole('button', { name: 'Insert', exact: true })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(dialog).toBeHidden()
  await expect(editor.locator('figure.visual-media[data-kind="video"] video')).toBeVisible()
  await expect(editor).toBeFocused()
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toMatch(/^#import "sakka\.typ": media\n\nFirst\n\nSecondx\n\n#media\("blog\/clip\.webm"\)/)
})
