// A background colour in an element's static class and another in its bound :class compete for the same state
// (base, or one variant such as hover). Both rules have the same specificity, so the one UnoCSS emits last wins,
// whatever the condition picks. UnoCSS emits bg-transparent after the admin tint rules and bg-admin-surface after
// bg-admin-accent-soft, so a static fill beside a conditional one hid the selected and active tints. Put the fill
// in each branch of the condition instead.
//
// The real UnoCSS generator with the real config decides which classes set a background colour and in what order
// their rules come, so shortcuts count and class names that generate nothing (bg-btn, bg-section) do not. A bound
// fill that wins (marked !important, as the *-active shortcuts are, or emitted after the static one) passes.
// Classes held in script variables are not seen.
import { readFileSync, readdirSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, it } from 'vitest'
import { createGenerator, toEscapedSelector, type UnoGenerator } from 'unocss'
import unoConfig from '../../uno.config'

const SRC = join(__dirname, '..')

function vueFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const path = join(dir, entry.name)
    if (entry.isDirectory()) return vueFiles(path)
    return entry.name.endsWith('.vue') ? [path] : []
  })
}

/** Replaces every character of a match except newlines with spaces, so offsets and line numbers stay put. */
const blank = (text: string): string => text.replace(/[^\n]/g, ' ')

/** The root <template> block of a single-file component, with comments and interpolations blanked out. */
function templateOf(source: string): { text: string; offset: number } | null {
  const match = /^<template\b[^>]*>([\s\S]*)^<\/template>/m.exec(source)
  if (!match) return null
  const text = match[1]!.replace(/<!--[\s\S]*?-->/g, blank).replace(/\{\{[\s\S]*?\}\}/g, blank)
  return { text, offset: match.index + match[0].indexOf('>') + 1 }
}

interface StartTag {
  name: string
  /** Offset of the `<` within the text that was scanned. */
  index: number
  attributes: Map<string, string>
}

/** Every start tag in a template, with its attributes. Quoted values may hold `>` (arrow functions, comparisons). */
function startTags(template: string): StartTag[] {
  const tags: StartTag[] = []
  const open = /<([A-Za-z][\w.:-]*)/g
  let match: RegExpExecArray | null
  while ((match = open.exec(template))) {
    const attributes = new Map<string, string>()
    let i = match.index + match[0].length
    while (i < template.length) {
      while (/\s/.test(template[i] ?? '')) i++
      if (template[i] === '>' || template.startsWith('/>', i)) break
      const name = /^[^\s=>/]+/.exec(template.slice(i))?.[0]
      if (!name) { i++; continue }
      i += name.length
      while (/\s/.test(template[i] ?? '')) i++
      let value = ''
      if (template[i] === '=') {
        i++
        while (/\s/.test(template[i] ?? '')) i++
        const quote = template[i]
        if (quote === '"' || quote === "'") {
          const end = template.indexOf(quote, i + 1)
          value = template.slice(i + 1, end < 0 ? template.length : end)
          i = end < 0 ? template.length : end + 1
        } else {
          value = /^[^\s>]*/.exec(template.slice(i))![0]
          i += value.length
        }
      }
      attributes.set(name, value)
    }
    tags.push({ name: match[1]!, index: match.index, attributes })
    open.lastIndex = i
  }
  return tags
}

/** The class names in the string literals of a bound class expression (quoted strings and template literals). */
function boundClasses(expression: string): string[] {
  const literals = [...expression.matchAll(/'([^']*)'|"([^"]*)"|`([^`]*)`/g)]
    .map(match => match[1] ?? match[2] ?? (match[3] ?? '').replace(/\$\{[^}]*\}/g, ' '))
  return literals.flatMap(literal => literal.split(/\s+/)).filter(Boolean)
}

const escapeRegExp = (text: string): string => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

interface Fill {
  className: string
  /** The rule's selector with the class's own selector taken out, plus any enclosing at-rule: '' for the base
   *  state, ':hover' for hover:bg-*. */
  state: string
  /** Which rule wins between two fills for one state: !important first, then the later rule. */
  rank: [important: number, position: number]
}

/** The background colours the given classes set, from the CSS UnoCSS generates for them together. */
async function fills(uno: UnoGenerator, classNames: string[]): Promise<Fill[]> {
  const owners = classNames.map(className => ({ className, own: new RegExp(`${escapeRegExp(toEscapedSelector(className))}(?![\\w\\\\-])`) }))
  const { css } = await uno.generate(new Set(classNames), { preflights: false, safelist: false })
  const found: Fill[] = []
  const wrappers: string[] = []
  let last = 0
  let position = 0
  for (let i = 0; i < css.length; i++) {
    if (css[i] === '{') {
      wrappers.push(css.slice(last, i).replace(/\/\*[\s\S]*?\*\//g, '').trim())
      last = i + 1
    } else if (css[i] === '}') {
      const body = css.slice(last, i)
      const prelude = wrappers.pop() ?? ''
      last = i + 1
      position++
      const background = /(?:^|;)\s*background(?:-color)?\s*:([^;]*)/.exec(body)
      if (prelude.startsWith('@') || !background) continue
      const atRules = wrappers.filter(wrapper => wrapper.startsWith('@')).join(' ')
      const important = /!\s*important/.test(background[1]!) ? 1 : 0
      for (const selector of prelude.split(',').map(part => part.trim())) {
        for (const { className, own } of owners) {
          if (own.test(selector)) found.push({ className, state: `${atRules} ${selector.replace(own, '')}`.trim(), rank: [important, position] })
        }
      }
    }
  }
  return found
}

const beats = (a: Fill, b: Fill): boolean => a.rank[0] !== b.rank[0] ? a.rank[0] > b.rank[0] : a.rank[1] > b.rank[1]

interface HiddenFill {
  /** `path:line <tag>` of the element. */
  where: string
  /** The static class that wins, and the bound classes it hides. */
  staticFill: string
  hidden: string[]
}

/** Elements in one component where a background colour in the static class wins over one in the bound :class. */
async function hiddenFills(uno: UnoGenerator, name: string, source: string): Promise<HiddenFill[]> {
  const template = templateOf(source)
  if (!template) return []
  const results: HiddenFill[] = []
  for (const tag of startTags(template.text)) {
    const staticClass = tag.attributes.get('class')
    const bound = tag.attributes.get(':class') ?? tag.attributes.get('v-bind:class')
    if (staticClass === undefined || bound === undefined) continue
    const staticNames = new Set(staticClass.split(/\s+/).filter(Boolean))
    const boundNames = new Set(boundClasses(bound).filter(className => !staticNames.has(className)))
    if (staticNames.size === 0 || boundNames.size === 0) continue
    const all = await fills(uno, [...staticNames, ...boundNames])
    const line = source.slice(0, template.offset + tag.index).split('\n').length
    for (const staticFill of all.filter(fill => staticNames.has(fill.className))) {
      const hidden = all.filter(fill => boundNames.has(fill.className) && fill.state === staticFill.state && beats(staticFill, fill))
      if (hidden.length) {
        results.push({ where: `${name}:${line} <${tag.name}>`, staticFill: staticFill.className, hidden: [...new Set(hidden.map(fill => fill.className))] })
      }
    }
  }
  return results
}

describe('static and bound background colours', () => {
  it('no static background colour hides one set by the bound :class', async () => {
    const uno = await createGenerator(unoConfig)
    const results: HiddenFill[] = []
    for (const file of vueFiles(SRC)) {
      results.push(...await hiddenFills(uno, relative(SRC, file).replaceAll('\\', '/'), readFileSync(file, 'utf8')))
    }
    expect(results).toEqual([])
  }, 60_000)

  it('finds a static fill that hides a conditional one, in the base state and in a variant', async () => {
    const uno = await createGenerator(unoConfig)
    const source = [
      '<template>',
      '  <div>',
      '    <button class="px-2 bg-transparent" :class="on ? \'bg-admin-accent-soft\' : \'text-admin-fg\'" @click="go(x => x > 1)">a</button>',
      '    <div',
      '      class="hover:bg-admin-surface"',
      '      :class="{ \'hover:bg-admin-accent-soft\': on }"',
      '    >b</div>',
      '    <span class="bg-admin-surface!" :class="on && \'bg-transparent\'">c</span>',
      '  </div>',
      '</template>',
    ].join('\n')
    expect(await hiddenFills(uno, 'Example.vue', source)).toEqual([
      { where: 'Example.vue:3 <button>', staticFill: 'bg-transparent', hidden: ['bg-admin-accent-soft'] },
      { where: 'Example.vue:4 <div>', staticFill: 'hover:bg-admin-surface', hidden: ['hover:bg-admin-accent-soft'] },
      { where: 'Example.vue:8 <span>', staticFill: 'bg-admin-surface!', hidden: ['bg-transparent'] },
    ])
  })

  it('passes bound fills that win, fills in other states, and classes that set no colour', async () => {
    const uno = await createGenerator(unoConfig)
    const source = [
      '<template>',
      '  <!-- <div class="bg-transparent" :class="\'bg-admin-surface\'"></div> -->',
      '  <div class="bg-admin-surface" :class="on ? \'hover:bg-admin-accent-soft\' : \'\'">',
      '    <button class="px-2" :class="on ? \'bg-admin-accent-soft\' : \'bg-transparent\'">a</button>',
      '    <button class="select-trigger" :class="on && \'select-trigger-active\'">b</button>',
      '    <button class="bg-transparent" :class="on && \'bg-admin-accent-soft!\'">c</button>',
      '    <span class="bg-cover bg-btn" :class="on && \'bg-admin-surface\'">d</span>',
      '  </div>',
      '</template>',
    ].join('\n')
    expect(await hiddenFills(uno, 'Example.vue', source)).toEqual([])
  })
})
