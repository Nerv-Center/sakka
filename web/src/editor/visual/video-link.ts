// Video links and file names as `sakka.typ` reads them.

/** The extensions `sakka.typ` draws as a video, whatever the stored content type says. Same list as `_video-exts` in sakka_helpers.typ. */
export const VIDEO_EXTENSIONS = ['.mp4', '.webm', '.mov', '.ogg', '.ogv'] as const

/** A YouTube video id. */
export const YOUTUBE_ID = /^[A-Za-z0-9_-]{11}$/
const youtubeHosts = new Set(['youtube.com', 'www.youtube.com', 'm.youtube.com'])
const nocookieHosts = new Set(['youtube-nocookie.com', 'www.youtube-nocookie.com'])

/**
 * The video id of a YouTube watch, short, embed or youtu.be link, or undefined for any other link.
 * Other query parameters and the hash are ignored; a link with credentials or a port is refused.
 */
export function youtubeId(link: string): string | undefined {
  let url: URL
  try { url = new URL(link.trim()) } catch { return undefined }
  if (url.protocol !== 'http:' && url.protocol !== 'https:' || url.username || url.password || url.port) return undefined
  const host = url.hostname, path = url.pathname
  // `/prefix/ID` with at most one trailing slash.
  const segment = (prefix: string) => {
    if (!path.startsWith(prefix)) return undefined
    const rest = path.slice(prefix.length)
    return rest.endsWith('/') ? rest.slice(0, -1) : rest
  }
  let id: string | null | undefined
  if (youtubeHosts.has(host)) id = path === '/watch' ? url.searchParams.get('v') : segment('/shorts/') ?? segment('/embed/')
  else if (host === 'youtu.be') id = segment('/')
  else if (nocookieHosts.has(host)) id = segment('/embed/')
  return id && YOUTUBE_ID.test(id) ? id : undefined
}
