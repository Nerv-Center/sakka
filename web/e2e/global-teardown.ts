import { rmSync } from 'fs'

export default async function globalTeardown() {
  // Kill the server process
  const pid = process.env.TEST_SERVER_PID
  if (pid) {
    try {
      process.kill(Number(pid))
    } catch {
      // already dead
    }
  }

  // Clean up temp directory
  const tempDir = process.env.TEST_TEMP_DIR
  if (tempDir) {
    try {
      rmSync(tempDir, { recursive: true, force: true })
    } catch {
      // best effort
    }
  }
}
