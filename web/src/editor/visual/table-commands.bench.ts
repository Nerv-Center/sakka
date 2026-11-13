import { bench } from 'vitest'
import { TABLE_LIMITS } from './clipboard'
import { planImportTable } from './table-commands'
import { tableSession } from './table-test-fixtures'

// A table of the largest cells, as much text as an import may hold.
const snapshot = tableSession('').snapshot()
const cell = [{ kind: 'text' as const, text: 'x'.repeat(TABLE_LIMITS.maxCellBytes) }]
const table = { header: false, rows: [Array.from({ length: 64 }, () => cell)] }
bench('plan the import of a 1 MiB table', () => {
  if ('code' in planImportTable(table, undefined, snapshot)) throw new Error('Import was rejected')
}, { time: 2000, iterations: 10, warmupTime: 200, warmupIterations: 2 })
