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

// Colors match the oneDark palette used by the existing StreamLanguage tokenizer
const typstHighlightStyle = HighlightStyle.define([
  { tag: tags.heading,      color: '#e5c07b', fontWeight: 'bold' },
  { tag: tags.keyword,      color: '#c678dd' },
  { tag: tags.variableName, color: '#61afef' },
  { tag: tags.string,       color: '#98c379' },
  { tag: tags.lineComment,  color: '#5c6370', fontStyle: 'italic' },
  { tag: tags.blockComment, color: '#5c6370', fontStyle: 'italic' },
  { tag: tags.atom,         color: '#d19a66' },  // math
  { tag: tags.number,       color: '#d19a66' },
  { tag: tags.strong,       fontWeight: 'bold' },
  { tag: tags.emphasis,     fontStyle: 'italic' },
  { tag: tags.labelName,    color: '#56b6c2' },  // labels & refs
])

// Public API: identical signature to the old StreamLanguage version.
// EditorPage.vue requires no changes.
export function typstLanguage() {
  return [
    new LanguageSupport(lrLanguage),
    syntaxHighlighting(typstHighlightStyle),
  ]
}
