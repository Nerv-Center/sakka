import { test, expect } from './fixtures'
import { apiFetch } from './_helpers'

const KEY_NAME = 'Virtual key'

// Chromium's virtual authenticator answers navigator.credentials, so both
// ceremonies run in a real browser against the server's WebAuthn checks.
test.afterEach(async () => {
  const passkeys: { id: number; name: string }[] = await (await apiFetch('/auth/passkeys')).json()
  for (const passkey of passkeys.filter(entry => entry.name === KEY_NAME)) {
    const deleted = await apiFetch(`/auth/passkeys/${passkey.id}`, { method: 'DELETE' })
    expect(deleted.ok).toBe(true)
  }
})

test('a passkey registered on the profile page signs the user in', async ({ page, context }) => {
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      protocol: 'ctap2',
      transport: 'internal',
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  })

  await page.goto('/_kanri/profile')
  await page.getByRole('button', { name: /add passkey/i }).click()
  await page.getByPlaceholder(/passkey name/i).fill(KEY_NAME)
  const started = page.waitForResponse(response => response.url().endsWith('/api/auth/passkey/register/start'))
  await page.getByRole('button', { name: 'Register' }).click()
  const userId: string = (await (await started).json()).options.publicKey.user.id
  await expect(page.getByText(KEY_NAME, { exact: true })).toBeVisible()
  const { credentials } = await cdp.send('WebAuthn.getCredentials', { authenticatorId })
  expect(credentials).toHaveLength(1)
  const registered = credentials[0]!

  // The server registers passkeys with residentKey "discouraged", so the
  // virtual authenticator stores a credential the browser cannot offer
  // without a credential ID, and sign-in sends none. Some authenticators, such
  // as iCloud Keychain, store every passkey as discoverable; store the same key
  // that way to sign in as they would.
  expect(registered.isResidentCredential).toBe(false)
  await cdp.send('WebAuthn.removeCredential', { authenticatorId, credentialId: registered.credentialId })
  await cdp.send('WebAuthn.addCredential', {
    authenticatorId,
    credential: {
      ...registered,
      isResidentCredential: true,
      rpId: new URL(page.url()).hostname,
      userHandle: Buffer.from(userId, 'base64url').toString('base64'),
    },
  })

  const admin = await (await page.request.get('/api/auth/me')).json()
  await context.clearCookies()
  await page.goto('/_kanri/login')
  await page.getByRole('button', { name: /sign in with passkey/i }).click()
  await page.waitForURL(url => !url.pathname.endsWith('/login'))

  const me = await page.request.get('/api/auth/me')
  expect(me.ok()).toBe(true)
  expect((await me.json()).username).toBe(admin.username)
  const after = await cdp.send('WebAuthn.getCredentials', { authenticatorId })
  expect(after.credentials[0]!.signCount).toBeGreaterThan(registered.signCount)
})
