/**
 * DOM-based Typst syntax highlighter for LSP hover tooltips.
 * Uses a MutationObserver to detect when `.cm-tooltip.documentation` appears,
 * then syntax-highlights any <code class="language-typc|typst"> blocks inside.
 */

const KEYWORDS = new Set([
  'let', 'set', 'show', 'import', 'include', 'if', 'else', 'for', 'while',
  'return', 'break', 'continue', 'in', 'not', 'and', 'or',
  'true', 'false', 'context',
])

const TYPES = new Set([
  'int', 'float', 'str', 'bool', 'array', 'dictionary', 'content',
  'length', 'angle', 'ratio', 'relative', 'fraction', 'color',
  'alignment', 'function', 'label', 'selector', 'location',
  'any', 'type', 'bytes', 'datetime', 'duration', 'version',
  'none', 'auto',
])

function esc(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

function sp(cls: string, text: string): string {
  return `<span class="typ-${cls}">${esc(text)}</span>`
}

/** Exported for testing. */
export function tokenize(code: string): string {
  let out = ''
  let i = 0

  while (i < code.length) {
    if (code[i] === '/' && code[i + 1] === '/') {
      let end = code.indexOf('\n', i)
      if (end === -1) end = code.length
      out += sp('comment', code.slice(i, end))
      i = end
      continue
    }

    if (code[i] === '"') {
      let j = i + 1
      while (j < code.length && code[j] !== '"') {
        if (code[j] === '\\') j++
        j++
      }
      j = Math.min(j + 1, code.length)
      out += sp('string', code.slice(i, j))
      i = j
      continue
    }

    if (/[0-9]/.test(code[i]) && (i === 0 || /[\s,(:=+\-*/|]/.test(code[i - 1]))) {
      let j = i
      while (j < code.length && /[0-9._a-z%]/.test(code[j])) j++
      out += sp('number', code.slice(i, j))
      i = j
      continue
    }

    if (code[i] === '#') {
      let j = i + 1
      while (j < code.length && /[\w-]/.test(code[j])) j++
      const word = code.slice(i + 1, j)
      out += sp(KEYWORDS.has(word) ? 'keyword' : 'func', code.slice(i, j))
      i = j
      continue
    }

    if (/[a-zA-Z_]/.test(code[i])) {
      let j = i
      while (j < code.length && /[\w-]/.test(code[j])) j++
      const word = code.slice(i, j)
      const nx = code.slice(j).match(/^\s*(.)/)?.[1]
      if (KEYWORDS.has(word)) out += sp('keyword', word)
      else if (TYPES.has(word)) out += sp('type', word)
      else if (nx === '(') out += sp('func', word)
      else if (nx === ':') out += sp('param', word)
      else out += esc(word)
      i = j
      continue
    }

    if ('=<>!+-*/|&'.includes(code[i])) {
      out += sp('operator', code[i])
      i++
      continue
    }

    if ('(){}[]:;,.'.includes(code[i])) {
      out += sp('punct', code[i])
      i++
      continue
    }

    out += esc(code[i])
    i++
  }

  return out
}

function highlightTooltip(tooltip: Element) {
  const preCode = tooltip.querySelectorAll('pre code')
  for (const block of preCode) {
    if (block.getAttribute('data-highlighted')) continue
    block.setAttribute('data-highlighted', '1')
    block.innerHTML = tokenize(block.textContent ?? '')
  }
}

let observer: MutationObserver | null = null

/** Start observing the DOM for hover tooltips and highlight them. */
export function startHoverHighlighter() {
  if (observer) return
  observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      for (const node of mutation.addedNodes) {
        if (!(node instanceof HTMLElement)) continue
        if (node.classList?.contains('documentation')) {
          highlightTooltip(node)
        }
        if (node.classList?.contains('cm-tooltip')) {
          const doc = node.querySelector('.documentation')
          if (doc) highlightTooltip(doc)
        }
        node.querySelectorAll?.('.documentation')?.forEach(highlightTooltip)
      }
    }
  })
  observer.observe(document.body, { childList: true, subtree: true })
}

/** Stop observing. Call on editor unmount. */
export function stopHoverHighlighter() {
  observer?.disconnect()
  observer = null
}
