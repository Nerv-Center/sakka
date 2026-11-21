import { describe, expect, it } from 'vitest'
import { VIDEO_EXTENSIONS, youtubeId } from './video-link'

describe('youtubeId', () => {
  it('writes YouTube links in one form', () => {
    for (const link of ['https://youtu.be/dQw4w9WgXcQ?si=x', 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      'http://m.youtube.com/watch?feature=share&v=dQw4w9WgXcQ', 'https://youtube.com/watch?v=dQw4w9WgXcQ#t=3',
      'https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ', 'https://youtube-nocookie.com/embed/dQw4w9WgXcQ/',
      'https://youtube.com/shorts/dQw4w9WgXcQ/', 'https://www.youtube.com/embed/dQw4w9WgXcQ', '  https://youtu.be/dQw4w9WgXcQ  '])
      expect(youtubeId(link), link).toBe('dQw4w9WgXcQ')
    expect(youtubeId('https://youtu.be/a_b-c_d-e_f')).toBe('a_b-c_d-e_f')
  })
  it('rejects other video sites', () => {
    for (const link of ['https://vimeo.com/123', 'https://www.youtube.com/channel/x', 'https://youtu.be/dQw4w9WgXc',
      'https://youtu.be/dQw4w9WgXcQQ', 'https://youtu.be/dQw4w9WgXc!', 'https://www.youtube.com/watch?v=dQw4w9WgXc',
      'https://evil.example/youtube.com/watch?v=dQw4w9WgXcQ', 'https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ',
      'https://music.youtube.com/watch?v=dQw4w9WgXcQ', 'javascript:alert(1)', 'https://user@www.youtube.com/watch?v=dQw4w9WgXcQ',
      'https://user:pass@youtu.be/dQw4w9WgXcQ', 'https://www.youtube.com:8443/watch?v=dQw4w9WgXcQ', 'ftp://youtu.be/dQw4w9WgXcQ',
      'https://youtu.be/dQw4w9WgXcQ//', 'https://youtube.com/shorts/dQw4w9WgXcQ/extra', 'https://youtu.be/embed/dQw4w9WgXcQ',
      'https://youtube-nocookie.com/watch?v=dQw4w9WgXcQ', 'https://www.youtube.com/watch', 'https://www.youtube.com/watchlater?v=dQw4w9WgXcQ', 'dQw4w9WgXcQ', '', 'not a link'])
      expect(youtubeId(link), link).toBeUndefined()
  })
})

it('pins the video extension list', () => {
  expect(VIDEO_EXTENSIONS).toEqual(['.mp4', '.webm', '.mov', '.ogg', '.ogv'])
})
