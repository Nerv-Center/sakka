import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
import { detectIcon, detectIconFromLabel, isCustomImage, CONTACT_ICONS } from './contactIcons'

const VALID_ICON_IDS = CONTACT_ICONS.map(i => i.id)

describe('detectIcon (URL-based)', () => {
  it('detects GitHub from URL', () => {
    expect(detectIcon('https://github.com/username')).toBe('github')
    expect(detectIcon('https://github.com/org/repo')).toBe('github')
  })

  it('detects Twitter/X from URL', () => {
    expect(detectIcon('https://x.com/handle')).toBe('x')
    expect(detectIcon('https://twitter.com/handle')).toBe('x')
  })

  it('detects Mastodon from URL', () => {
    expect(detectIcon('https://mastodon.social/@user')).toBe('mastodon')
  })

  it('detects Discord from URL', () => {
    expect(detectIcon('https://discord.gg/invite')).toBe('discord')
    expect(detectIcon('https://discord.com/invite/abc')).toBe('discord')
  })

  it('detects YouTube from URL', () => {
    expect(detectIcon('https://youtube.com/@channel')).toBe('youtube')
    expect(detectIcon('https://www.youtube.com/watch?v=abc')).toBe('youtube')
  })

  it('detects LinkedIn from URL', () => {
    expect(detectIcon('https://linkedin.com/in/name')).toBe('linkedin')
  })

  it('detects Reddit from URL', () => {
    expect(detectIcon('https://reddit.com/r/sub')).toBe('reddit')
  })

  it('detects email from mailto', () => {
    expect(detectIcon('mailto:user@example.com')).toBe('email')
    expect(detectIcon('user@example.com')).toBe('email')
  })

  it('detects Codeberg from URL', () => {
    expect(detectIcon('https://codeberg.org/user')).toBe('codeberg')
  })

  it('detects GitLab from URL', () => {
    expect(detectIcon('https://gitlab.com/user/project')).toBe('gitlab')
  })

  it('detects Telegram from URL', () => {
    expect(detectIcon('https://t.me/channel')).toBe('telegram')
    expect(detectIcon('https://telegram.me/user')).toBe('telegram')
  })

  it('detects Bluesky from URL', () => {
    expect(detectIcon('https://bsky.app/profile/user')).toBe('bluesky')
  })

  it('detects Steam from URL', () => {
    expect(detectIcon('https://store.steampowered.com/app/123')).toBe('steam')
    expect(detectIcon('https://steamcommunity.com/id/user')).toBe('steam')
  })

  it('detects Ko-fi from URL', () => {
    expect(detectIcon('https://ko-fi.com/user')).toBe('kofi')
  })

  it('detects Patreon from URL', () => {
    expect(detectIcon('https://patreon.com/creator')).toBe('patreon')
  })

  it('detects Substack from URL', () => {
    expect(detectIcon('https://user.substack.com')).toBe('substack')
  })

  it('detects itch.io from URL', () => {
    expect(detectIcon('https://user.itch.io/game')).toBe('itchdotio')
  })

  it('falls back to link for unknown URLs', () => {
    expect(detectIcon('https://example.com')).toBe('link')
    expect(detectIcon('https://my-cool-site.org')).toBe('link')
  })

  it('falls back to link for empty input', () => {
    expect(detectIcon('')).toBe('link')
    expect(detectIcon('  ')).toBe('link')
  })
})

describe('detectIconFromLabel', () => {
  it('matches exact label', () => {
    expect(detectIconFromLabel('GitHub')).toBe('github')
    expect(detectIconFromLabel('Discord')).toBe('discord')
    expect(detectIconFromLabel('Email')).toBe('email')
  })

  it('matches keywords in label', () => {
    expect(detectIconFromLabel('My GitHub Profile')).toBe('github')
    expect(detectIconFromLabel('Join our Discord')).toBe('discord')
  })

  it('detects all curated icons by their exact label', () => {
    for (const icon of CONTACT_ICONS) {
      if (icon.id === 'link') continue
      expect(detectIconFromLabel(icon.label)).toBe(icon.id)
    }
  })

  it('falls back to link for unknown text', () => {
    expect(detectIconFromLabel('Something random')).toBe('link')
    expect(detectIconFromLabel('')).toBe('link')
  })
})

describe('isCustomImage', () => {
  it('recognizes media paths', () => {
    expect(isCustomImage('/media/icons/custom.svg')).toBe(true)
    expect(isCustomImage('/media/logo.png')).toBe(true)
  })

  it('recognizes external URLs', () => {
    expect(isCustomImage('https://example.com/icon.png')).toBe(true)
    expect(isCustomImage('http://example.com/icon.svg')).toBe(true)
  })

  it('rejects icon names', () => {
    expect(isCustomImage('github')).toBe(false)
    expect(isCustomImage('email')).toBe(false)
    expect(isCustomImage('')).toBe(false)
  })
})

describe('property tests', () => {
  it('prop: detectIcon always returns a valid icon id', () => {
    fc.assert(fc.property(fc.string(), (url) => {
      const result = detectIcon(url)
      expect(VALID_ICON_IDS).toContain(result)
    }))
  })

  it('prop: detectIcon never throws', () => {
    fc.assert(fc.property(fc.string(), (url) => {
      expect(() => detectIcon(url)).not.toThrow()
    }))
  })

  it('prop: detectIconFromLabel always returns a valid icon id', () => {
    fc.assert(fc.property(fc.string(), (label) => {
      const result = detectIconFromLabel(label)
      expect(VALID_ICON_IDS).toContain(result)
    }))
  })

  it('prop: detectIcon is case-insensitive for domains', () => {
    fc.assert(fc.property(
      fc.constantFrom('github.com', 'discord.gg', 'youtube.com', 'reddit.com'),
      fc.stringMatching(/^[a-zA-Z0-9_-]{1,15}$/),
      (domain, path) => {
        const lower = detectIcon(`https://${domain}/${path}`)
        const upper = detectIcon(`https://${domain.toUpperCase()}/${path}`)
        expect(lower).toBe(upper)
      },
    ))
  })

  it('prop: isCustomImage only true for URLs or /media/ paths', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-z]{1,20}$/),
      (name) => {
        // Plain alphanumeric strings (icon ids) should never be custom images
        expect(isCustomImage(name)).toBe(false)
      },
    ))
  })
})
