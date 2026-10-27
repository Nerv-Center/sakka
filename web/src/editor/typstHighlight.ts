import { LRLanguage, LanguageSupport, HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { styleTags, tags } from '@lezer/highlight'
import { parser } from './typst-parser.js'

// Map grammar node names → Lezer highlight tags
const typstParser = parser.configure({
  props: [
    styleTags({
      Heading: tags.heading,
      LineComment: tags.lineComment,
      BlockComment: tags.blockComment,
      RawBlock: tags.string,
      RawInline: tags.string,
      MathInline: tags.atom,
      Label: tags.labelName,
      Ref: tags.labelName,
      CodeKeyword: tags.keyword,
      CodeExpr: tags.variableName,
      Strong: tags.strong,
      Emph: tags.emphasis,
      StringLiteral: tags.string,
      Number: tags.number,
    }),
  ],
})

const lrLanguage = LRLanguage.define({
  parser: typstParser,
  languageData: {
    commentTokens: { line: '//', block: { open: '/*', close: '*/' } },
  },
})

// Syntax palettes follow CodeMirror's active theme, including independent editor themes.
function highlightStyle(themeType: 'light' | 'dark') {
  const colours = themeType === 'light'
    ? { heading: '#704b18', keyword: '#6f2c91', variable: '#22588a', string: '#356324',
      comment: '#606b77', number: '#925122', label: '#176777' }
    : { heading: '#e5c07b', keyword: '#c678dd', variable: '#61afef', string: '#98c379',
      comment: '#abb2bf', number: '#d19a66', label: '#56b6c2' }
  return HighlightStyle.define([
    { tag: tags.heading, color: colours.heading, fontWeight: 'bold' },
    { tag: tags.keyword, color: colours.keyword },
    { tag: tags.variableName, color: colours.variable },
    { tag: tags.string, color: colours.string },
    { tag: tags.lineComment, color: colours.comment, fontStyle: 'italic' },
    { tag: tags.blockComment, color: colours.comment, fontStyle: 'italic' },
    { tag: tags.atom, color: colours.number },
    { tag: tags.number, color: colours.number },
    { tag: tags.strong, fontWeight: 'bold' },
    { tag: tags.emphasis, fontStyle: 'italic' },
    { tag: tags.labelName, color: colours.label },
  ], { themeType })
}
const lightHighlightStyle = highlightStyle('light')
const darkHighlightStyle = highlightStyle('dark')

// Public API: identical signature to the old StreamLanguage version.
// EditorPage.vue requires no changes.
export function typstLanguage() {
  return [
    new LanguageSupport(lrLanguage),
    syntaxHighlighting(lightHighlightStyle),
    syntaxHighlighting(darkHighlightStyle),
  ]
}
