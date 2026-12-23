/**
 * Sends one request at a time. A call made while one runs waits, and a later call replaces the waiting one.
 * An outdated answer is dropped: a newer call was made, or `outdate()` ran after the request was sent.
 * It never cancels a request that was already sent.
 */
export interface NewestRequestOptions<A, R> {
  /** Runs when the request is sent, not when it is asked for, so it reads the values of that moment. */
  send: (argument: A) => Promise<R>
  succeeded: (result: R, argument: A) => void
  failed: (error: unknown) => void
  /** Runs after `succeeded` or `failed`. */
  ended: () => void
}

export function createNewestRequest<A, R>(options: NewestRequestOptions<A, R>) {
  let version = 0
  let running = false
  let disposed = false
  let waiting: { argument: A; ended: Promise<void>; resolve: () => void } | undefined

  async function run(argument: A): Promise<void> {
    running = true
    const sent = version
    const current = () => !disposed && sent === version
    try {
      const result = await options.send(argument)
      if (current()) options.succeeded(result, argument)
    } catch (error) {
      if (current()) options.failed(error)
    }
    if (current()) options.ended()
    running = false
    const next = waiting
    waiting = undefined
    if (next) void run(next.argument).then(next.resolve)
  }

  /** Resolves once this request, or a newer one that replaced it, has ended. */
  function request(argument: A): Promise<void> {
    if (disposed) return Promise.resolve()
    version++
    if (!running) return run(argument)
    if (waiting) waiting.argument = argument
    else {
      let resolve!: () => void
      const ended = new Promise<void>(done => { resolve = done })
      waiting = { argument, ended, resolve }
    }
    return waiting.ended
  }

  return {
    request,
    /** Drops the answer of a request that was already sent; a waiting request is still sent. */
    outdate() { version++ },
    dispose() {
      disposed = true
      waiting?.resolve()
      waiting = undefined
    },
  }
}
