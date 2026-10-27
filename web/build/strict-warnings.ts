import { createLogger, type Logger } from 'vite'

/** Production build warnings reject the release candidate. */
export function strictBuildLogger(): Logger {
  const logger = createLogger()
  const reject = (message: string): never => {
    throw new Error(`Build warning: ${message}`)
  }
  logger.warn = reject
  logger.warnOnce = reject
  return logger
}
