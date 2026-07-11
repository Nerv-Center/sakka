/**
 * Restructures LSP hover tooltips into a tabbed layout.
 *
 * Watches for `.cm-tooltip .documentation` elements and transforms their
 * flat HTML content into: sticky signature header + Docs/Examples/Params tabs.
 *
 * Non-invasive: uses MutationObserver on the editor root, doesn't patch
 * codemirror-languageserver at all.
 */
import { tokenize } from './hoverHighlight'

/** Start observing an editor root element for tooltip mutations. */
export function startHoverTabs(root: HTMLElement): () => void {
  const observer = new MutationObserver((mutations) => {
    for (const m of mutations) {
      for (const node of m.addedNodes) {
        if (!(node instanceof HTMLElement)) continue
        // CM6 adds .cm-tooltip elements to the editor root
        const doc = node.matches('.cm-tooltip')
          ? node.querySelector('.documentation')
          : node.querySelector('.cm-tooltip .documentation')
        if (doc instanceof HTMLElement && !doc.dataset.tabbed) {
          restructureTooltip(doc)
        }
      }
    }
  })
  observer.observe(root, { childList: true, subtree: true })
  return () => observer.disconnect()
}

/** Parse the tooltip HTML and rebuild it as a tabbed layout. */
function restructureTooltip(doc: HTMLElement): void {
  doc.dataset.tabbed = '1'

  const html = doc.innerHTML
  if (!html || html.length < 50) return // too short to tab

  // Parse into sections: signature (first <pre>/<code>), description, examples, params
  const sections = parseSections(html)
  if (!sections) return // couldn't parse, leave as-is

  // Build tabbed DOM
  doc.innerHTML = ''
  doc.classList.add('tt-tabbed')

  // Signature header (always visible, syntax-highlighted)
  if (sections.signature) {
    const sig = document.createElement('div')
    sig.className = 'tt-sig'
    // Extract plain text from the signature HTML, then re-tokenize with colors
    const tmp = document.createElement('div')
    tmp.innerHTML = sections.signature
    const plainText = tmp.textContent ?? ''
    sig.innerHTML = tokenize(plainText)
    doc.appendChild(sig)
  }

  // Tab bar
  const tabs: { key: string; label: string; content: string }[] = []
  if (sections.description) tabs.push({ key: 'docs', label: 'Docs', content: sections.description })
  if (sections.examples) tabs.push({ key: 'examples', label: 'Examples', content: sections.examples })
  if (sections.params) tabs.push({ key: 'params', label: 'Params', content: sections.params })

  if (tabs.length <= 1) {
    // Not enough sections to tab — just show content below signature
    const body = document.createElement('div')
    body.className = 'tt-body'
    body.innerHTML = tabs[0]?.content ?? ''
    doc.appendChild(body)
    return
  }

  const tabBar = document.createElement('div')
  tabBar.className = 'tt-tabs'

  const bodies: HTMLElement[] = []
  tabs.forEach((tab, i) => {
    const btn = document.createElement('button')
    btn.className = 'tt-tab' + (i === 0 ? ' active' : '')
    btn.textContent = tab.label
    btn.addEventListener('click', (e) => {
      e.stopPropagation()
      tabBar.querySelectorAll('.tt-tab').forEach(t => t.classList.remove('active'))
      btn.classList.add('active')
      bodies.forEach((b, j) => b.style.display = j === i ? '' : 'none')
    })
    tabBar.appendChild(btn)

    const body = document.createElement('div')
    body.className = 'tt-body'
    body.innerHTML = tab.content
    body.style.display = i === 0 ? '' : 'none'
    bodies.push(body)
  })

  doc.appendChild(tabBar)
  bodies.forEach(b => doc.appendChild(b))
}

export interface Sections {
  signature: string | null
  description: string | null
  examples: string | null
  params: string | null
}

/**
 * Parse the flat HTML from tinymist's hover content into sections.
 * Uses DOM parsing internally but exported for testing via jsdom/happy-dom
 * or by passing a pre-built element.
 *
 * tinymist hover format (after marked.parse):
 *   <pre><code>let fn(params) = type;</code></pre>
 *   <hr>
 *   <p>Description...</p>
 *   <pre><code>#fn[example]</code></pre>
 *   <p>More description...</p>
 *   <h2>Positional Parameters</h2>
 *   <p>...</p>
 *   <h2>Named Parameters</h2>
 *   <p>...</p>
 */
export function parseSections(html: string): Sections | null {
  const tmp = document.createElement('div')
  tmp.innerHTML = html

  const children = Array.from(tmp.children) as HTMLElement[]
  if (children.length < 2) return null

  let signature: string | null = null
  const descParts: string[] = []
  const exampleParts: string[] = []
  const paramParts: string[] = []
  let section: 'desc' | 'examples' | 'params' = 'desc'

  for (let i = 0; i < children.length; i++) {
    const el = children[i]!
    const tag = el.tagName.toLowerCase()

    // First <pre> is the signature
    if (tag === 'pre' && signature === null) {
      signature = el.innerHTML
      continue
    }

    // <hr> after signature — skip
    if (tag === 'hr' && signature !== null && descParts.length === 0) {
      continue
    }

    // Headings switch to params section
    if (tag === 'h1' || tag === 'h2') {
      const text = el.textContent?.toLowerCase() ?? ''
      if (text.includes('parameter') || text.includes('param')) {
        section = 'params'
        paramParts.push(el.outerHTML)
        continue
      }
    }

    // <pre> blocks after the signature are examples
    if (tag === 'pre' && section === 'desc') {
      exampleParts.push(el.outerHTML)
      continue
    }

    // Route to current section
    switch (section) {
      case 'desc':
        descParts.push(el.outerHTML)
        break
      case 'params':
        paramParts.push(el.outerHTML)
        break
    }
  }

  // If no examples were found separately, don't create an examples tab
  const description = descParts.join('') || null
  const examples = exampleParts.join('') || null
  const params = paramParts.join('') || null

  // Only restructure if we have multiple sections
  if (!description && !examples && !params) return null

  return { signature, description, examples, params }
}
