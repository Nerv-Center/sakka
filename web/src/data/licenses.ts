export interface LicenseOption {
  name: string
  slug: string
  desc: string
}

export const LICENSE_OPTIONS: LicenseOption[] = [
  { name: 'None', slug: '', desc: 'No license displayed on posts' },
  { name: 'CC BY 4.0', slug: 'CC-BY-4.0', desc: 'Credit the author. Commercial use OK.' },
  { name: 'CC BY-SA 4.0', slug: 'CC-BY-SA-4.0', desc: 'Credit + share alike. Commercial OK.' },
  { name: 'CC BY-NC 4.0', slug: 'CC-BY-NC-4.0', desc: 'Credit the author. Non-commercial only.' },
  { name: 'CC BY-NC-SA 4.0', slug: 'CC-BY-NC-SA-4.0', desc: 'Credit + share alike. Non-commercial.' },
  { name: 'CC BY-ND 4.0', slug: 'CC-BY-ND-4.0', desc: 'Credit, no derivatives. Commercial OK.' },
  { name: 'CC BY-NC-ND 4.0', slug: 'CC-BY-NC-ND-4.0', desc: 'Credit, no derivatives, non-commercial.' },
  { name: 'CC0 1.0 (Public Domain)', slug: 'CC0-1.0', desc: 'Public domain. No rights reserved.' },
  { name: 'GFDL 1.3', slug: 'GFDL-1.3', desc: 'GNU Free Documentation License.' },
  { name: 'All Rights Reserved', slug: 'All Rights Reserved', desc: 'No reuse without permission.' },
]

/** Find the display name for a license slug. Returns the slug itself if not a known preset. */
export function licenseName(slug: string | null | undefined): string | null {
  if (!slug) return null
  const opt = LICENSE_OPTIONS.find(o => o.slug === slug)
  return opt ? opt.name : slug
}
