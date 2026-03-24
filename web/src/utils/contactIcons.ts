/** Curated contact icon definitions for the admin UI. */

export interface ContactIconDef {
  /** Icon key — matches CSS class .contact-icon--{key} */
  id: string
  /** Display label in the picker */
  label: string
  /** Keywords for auto-detect from link label/URL */
  keywords: string[]
  /** Whether this is a brand icon (Simple Icons licensing applies) */
  brand: boolean
}

export const CONTACT_ICONS: ContactIconDef[] = [
  // Generic
  { id: 'link', label: 'Link', keywords: [], brand: false },
  { id: 'email', label: 'Email', keywords: ['email', 'mail', 'e-mail', 'mailto'], brand: false },
  { id: 'website', label: 'Website', keywords: ['website', 'homepage'], brand: false },
  { id: 'rss', label: 'RSS', keywords: ['rss', 'feed', 'atom'], brand: true },
  // Code forges
  { id: 'github', label: 'GitHub', keywords: ['github', 'gh'], brand: true },
  { id: 'gitlab', label: 'GitLab', keywords: ['gitlab'], brand: true },
  { id: 'codeberg', label: 'Codeberg', keywords: ['codeberg'], brand: true },
  { id: 'bitbucket', label: 'Bitbucket', keywords: ['bitbucket'], brand: true },
  // Social
  { id: 'x', label: 'X / Twitter', keywords: ['twitter', 'x.com', 'tweet'], brand: true },
  { id: 'mastodon', label: 'Mastodon', keywords: ['mastodon', 'fediverse', 'toot'], brand: true },
  { id: 'bluesky', label: 'Bluesky', keywords: ['bluesky', 'bsky'], brand: true },
  { id: 'threads', label: 'Threads', keywords: ['threads'], brand: true },
  // Chat
  { id: 'discord', label: 'Discord', keywords: ['discord'], brand: true },
  { id: 'matrix', label: 'Matrix', keywords: ['matrix', 'element'], brand: true },
  { id: 'telegram', label: 'Telegram', keywords: ['telegram', 't.me'], brand: true },
  { id: 'signal', label: 'Signal', keywords: ['signal'], brand: true },
  // Video
  { id: 'youtube', label: 'YouTube', keywords: ['youtube', 'yt'], brand: true },
  { id: 'twitch', label: 'Twitch', keywords: ['twitch'], brand: true },
  { id: 'tiktok', label: 'TikTok', keywords: ['tiktok'], brand: true },
  // Professional / News
  { id: 'linkedin', label: 'LinkedIn', keywords: ['linkedin'], brand: true },
  { id: 'reddit', label: 'Reddit', keywords: ['reddit'], brand: true },
  { id: 'ycombinator', label: 'Hacker News', keywords: ['hackernews', 'hn', 'ycombinator', 'hacker news'], brand: true },
  // Photos
  { id: 'instagram', label: 'Instagram', keywords: ['instagram', 'ig', 'insta'], brand: true },
  { id: 'facebook', label: 'Facebook', keywords: ['facebook', 'fb'], brand: true },
  { id: 'pinterest', label: 'Pinterest', keywords: ['pinterest'], brand: true },
  // Publishing
  { id: 'wordpress', label: 'WordPress', keywords: ['wordpress', 'wp'], brand: true },
  { id: 'medium', label: 'Medium', keywords: ['medium'], brand: true },
  { id: 'substack', label: 'Substack', keywords: ['substack'], brand: true },
  // Funding
  { id: 'patreon', label: 'Patreon', keywords: ['patreon'], brand: true },
  { id: 'kofi', label: 'Ko-fi', keywords: ['kofi', 'ko-fi'], brand: true },
  { id: 'buymeacoffee', label: 'Buy Me a Coffee', keywords: ['buymeacoffee', 'buy me a coffee', 'bmac'], brand: true },
  // Gaming
  { id: 'steam', label: 'Steam', keywords: ['steam', 'valve'], brand: true },
  { id: 'itchdotio', label: 'itch.io', keywords: ['itch', 'itch.io', 'itchio'], brand: true },
  // Security
  { id: 'keybase', label: 'Keybase', keywords: ['keybase'], brand: true },
  { id: 'gnuprivacyguard', label: 'GPG / PGP', keywords: ['gpg', 'pgp', 'gnupg', 'key', 'pubkey'], brand: true },
]

/**
 * Auto-detect the best icon match from a URL string.
 * Checks the hostname and path against known brand keywords.
 * Returns the icon id or 'link' as fallback.
 */
export function detectIcon(url: string): string {
  const lower = url.toLowerCase().trim()
  if (!lower) return 'link'

  // Email detection — only for mailto: or bare email (no slashes = not a URL)
  if (lower.startsWith('mailto:')) return 'email'
  if (lower.includes('@') && !lower.includes('/')) return 'email'

  // Extract hostname for URL-based matching
  let hostname = ''
  try {
    hostname = new URL(lower.startsWith('http') ? lower : 'https://' + lower).hostname
  } catch {
    // Not a valid URL — fall back to keyword matching on raw text
  }

  // Match against keywords on hostname only (avoids false positives from paths)
  if (hostname) {
    for (const icon of CONTACT_ICONS) {
      for (const kw of icon.keywords) {
        if (hostname.includes(kw)) return icon.id
      }
    }
  }

  return 'link'
}

/**
 * Detect icon from a label string (secondary, for when URL is empty).
 * Matches exact labels and keywords.
 */
export function detectIconFromLabel(label: string): string {
  const lower = label.toLowerCase().trim()
  if (!lower) return 'link'

  for (const icon of CONTACT_ICONS) {
    if (icon.label.toLowerCase() === lower) return icon.id
  }
  for (const icon of CONTACT_ICONS) {
    for (const kw of icon.keywords) {
      if (lower.includes(kw)) return icon.id
    }
  }

  return 'link'
}

/** Check if an icon value is a custom image (media URL or external URL). */
export function isCustomImage(icon: string): boolean {
  return icon.startsWith('/media/') || icon.startsWith('http://') || icon.startsWith('https://')
}
