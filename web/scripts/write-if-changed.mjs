// Write a generated file only when its contents change.
//
// engine/build.rs declares web/src as a rerun trigger, so a generator that
// rewrites an unchanged file under web/src makes the next Cargo build rerun the
// build script and recompile the engine.
import { readFile, writeFile } from 'node:fs/promises'

/** Returns true when the file was written. */
export async function writeIfChanged(path, content) {
  const current = await readFile(path, 'utf8').catch(error => {
    if (error.code === 'ENOENT') return null
    throw error
  })
  if (current === content) return false
  await writeFile(path, content)
  return true
}
