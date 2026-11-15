import { bench } from 'vitest'
import { encodeInline } from './table-content'
import type { InlineRun } from './clipboard'

// A long pasted page: 8,000 bold words, each between about 40 characters of plain text.
const runs = Array.from({ length: 8000 }, (): InlineRun[] => [{ kind: 'text', text: ' some plain words around the next one ' }, { kind: 'strong', children: [{ kind: 'text', text: 'bold' }] }]).flat()
bench('encode 8,000 bold spans', () => {
  if ('code' in encodeInline(runs, { before: '', after: '', lineStart: true }, [], { charge() {}, maxBytes: 1 << 20 })) throw new Error('Encoding was rejected')
}, { time: 2000, iterations: 3, warmupTime: 0, warmupIterations: 1 })
