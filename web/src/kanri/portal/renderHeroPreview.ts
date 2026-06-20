export interface HeroPreviewItem {
  title: string
  summary?: string
  cover?: string
  kicker?: string
  link?: string
  date?: string
}

export function escHtml(s: unknown): string {
  if (!s) return ''
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

/** One client-side hero preview, mirroring partials/hero.html. `mode` is the
 *  resolved catalog mode; `items` are already sourced by the caller; `brand` is
 *  the focus side-head label (space name or site title). */
export function renderHeroPreview(
  sec: Record<string, unknown>,
  items: HeroPreviewItem[],
  mode: 'carousel' | 'focus',
  brand: string,
): string {
  const e = escHtml
  const style = typeof sec.hero_style === 'string' ? sec.hero_style : 'focus'
  const deco = typeof sec.decorator === 'string' ? sec.decorator : ''
  const img = typeof sec.hero_image === 'string' ? sec.hero_image : ''
  const solid = sec.sidebar_bg === 'solid'
  const decoClass = deco ? ` hero-deco--${e(deco)}` : ''

  let inner: string
  if (mode === 'carousel') {
    const slides = items.map(it => `<article class="carousel-slide hero-item">
      <div class="item-media">${it.cover ? `<img src="${e(it.cover)}" alt="${e(it.title)}" loading="lazy">` : ''}</div>
      <div class="slide-panel"></div>
      <div class="slide-caption">
        ${it.kicker ? `<span class="item-kicker">${e(it.kicker)}</span>` : ''}
        <h2 class="item-title">${e(it.title)}</h2>
        ${it.summary ? `<p class="item-summary">${e(it.summary)}</p>` : ''}
        <a class="item-cta" href="${e(it.link)}">Read</a>
      </div>
    </article>`).join('')
    inner = `<div class="hero hero--${e(style)} sakka-carousel" data-autoplay="true" data-interval="6000">
      <div class="carousel-viewport"><div class="carousel-track">${slides}</div></div>
      <button class="carousel-prev" aria-label="Previous"></button>
      <button class="carousel-next" aria-label="Next"></button>
      <div class="carousel-dots"></div>
    </div>`
  } else {
    const lead = items[0]
    const rest = items.slice(1)
    const leadHtml = lead ? `<article class="focus-lead hero-item" data-hero-lead="true">
      <a class="lead-link" href="${e(lead.link)}">
        <div class="item-media">${lead.cover ? `<img src="${e(lead.cover)}" alt="${e(lead.title)}" loading="lazy">` : ''}${lead.kicker ? `<span class="lead-kicker"><span class="item-kicker">${e(lead.kicker)}</span></span>` : ''}</div>
        <h2 class="item-title">${e(lead.title)}</h2>
        ${lead.summary ? `<p class="item-summary">${e(lead.summary)}</p>` : ''}
        <div class="item-meta">${e(lead.date)}</div>
      </a>
    </article>` : ''
    const rows = rest.map(it => `<li class="np-item">
      <a class="np-row" href="${e(it.link)}"><span class="np-title">${e(it.title)}</span><span class="np-meta">${e(it.date)}</span></a>
      <div class="np-reveal"><div class="np-marquee">
        <span class="np-tick">${it.cover ? `<span class="thumb" style="background-image:url('${e(it.cover)}')"></span>` : ''}<span class="tk">${e(it.title)}<b>//</b></span></span>
        <span class="np-tick" aria-hidden="true">${it.cover ? `<span class="thumb" style="background-image:url('${e(it.cover)}')"></span>` : ''}<span class="tk">${e(it.title)}<b>//</b></span></span>
      </div></div>
    </li>`).join('')
    const sideHtml = rest.length
      ? `<aside class="focus-side${solid ? ' solid' : ''}"><div class="side-head">${e(brand)}</div><ul class="np-index">${rows}</ul></aside>`
      : ''
    inner = `<div class="hero hero--${e(style)}">${leadHtml}${sideHtml}</div>`
  }

  const topBarHtml = sec.top_bar ? `<div class="hero-topbar"><div class="hero-brand">${e(brand)}</div></div>` : ''
  const mascotHtml = (deco && img)
    ? `<div class="hero-deco-image m-${e(sec.mascot_size ?? 'lg')} m-${e(sec.mascot_layer ?? 'behind')} m-anchor-${e(sec.mascot_anchor ?? 'bottom-right')}${sec.mascot_flip ? ' m-flip' : ''}" aria-hidden="true">
      <img class="mascot-photo" src="/media/${e(img)}" alt=""></div>`
    : ''
  const scrollCue = deco ? `<a class="hero-scroll-cue" href="#content">Scroll</a>` : ''
  return `<div class="hero-stage"><div class="hero-deco${decoClass}">${topBarHtml}${inner}${scrollCue}</div>${mascotHtml}</div>`
}
