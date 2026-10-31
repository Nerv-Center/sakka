import { describe, expect, it } from 'vitest'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { highlightingFor } from '@codemirror/language'
import { tags } from '@lezer/highlight'
import { typstLanguage } from './typstHighlight'

function colourFor(dark: boolean, tag: typeof tags.keyword): string {
  const state = EditorState.create({ extensions: [typstLanguage(), EditorView.theme({}, { dark })] })
  const name = highlightingFor(state, [tag])
  expect(name).toBeTruthy()
  const rules = state.facet(EditorView.styleModule).flatMap(module => module.getRules()).join('\n')
  const matching = rules.split('}').find(rule => rule.includes(`.${name} `) || rule.includes(`.${name}{`))
  const colour = matching?.match(/color:\s*(#[a-f0-9]{6})/i)?.[1]
  expect(colour).toBeTruthy()
  return colour!
}
function luminance(hex: string): number {
  const rgb = [1, 3, 5].map(at => parseInt(hex.slice(at, at + 2), 16) / 255)
    .map(value => value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4)
  return rgb[0]! * .2126 + rgb[1]! * .7152 + rgb[2]! * .0722
}
function contrast(a: string, b: string): number {
  const values = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return (values[0]! + .05) / (values[1]! + .05)
}
describe('Typst source colours', () => {
  it('selects a distinct palette with the actual CodeMirror theme', () => {
    expect(colourFor(false, tags.keyword)).not.toBe(colourFor(true, tags.keyword))
  })
  it.each([tags.heading, tags.keyword, tags.variableName, tags.string, tags.lineComment,
    tags.blockComment, tags.atom, tags.number, tags.labelName])('keeps syntax readable on light paper and both dark editor surfaces', tag => {
    expect(contrast(colourFor(false, tag), '#ffffff')).toBeGreaterThanOrEqual(4.5)
    for (const surface of ['#282c34', '#1e1e2e']) expect(contrast(colourFor(true, tag), surface)).toBeGreaterThanOrEqual(4.5)
  })
})
