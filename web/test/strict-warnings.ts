import { afterAll, afterEach } from 'vitest'
import { format } from 'node:util'
import { setImmediate as nextTurn } from 'node:timers/promises'

const warnings: string[] = []
const originalWarn = console.warn
console.warn = (...args: unknown[]) => {
  warnings.push(format(...args) || new Error('Empty console warning').stack || 'Empty console warning')
  originalWarn(...args)
}
const onWarning = (warning: Error) => warnings.push(warning.stack ?? warning.message)
process.on('warning', onWarning)

async function checkWarnings() {
  // Node delivers process warnings on the next turn, including during teardown.
  await nextTurn()
  if (warnings.length) {
    throw new Error(`Unexpected test warnings:\n${warnings.splice(0).join('\n')}`)
  }
}

afterEach(checkWarnings)
afterAll(async () => {
  try {
    await checkWarnings()
  } finally {
    console.warn = originalWarn
    process.off('warning', onWarning)
  }
})
