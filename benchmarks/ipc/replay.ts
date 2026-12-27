import { codecs, decode, type Codec } from './wire.ts'
import type { Snapshot } from '../../frontend/model.ts'

export function order(round: number) {
  // Four rounds put each codec in each position and after every other codec once.
  const start = Math.floor(round / 2)
  const sequence = [0, 1, 3, 2].map(i => codecs[(start + i) % codecs.length])
  return round % 2 ? sequence.reverse() : sequence
}

// Compare key sets and values, including explicit nulls and array order.
export function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false
  if (Array.isArray(a) !== Array.isArray(b)) return false
  const keys = Object.keys(a)
  return (
    keys.length === Object.keys(b).length &&
    keys.every(k => Object.hasOwn(b, k) && equal(Reflect.get(a, k), Reflect.get(b, k)))
  )
}

type Driver = {
  hidden: () => boolean
  request: (index: number) => Promise<unknown>
  render: (frame: Snapshot) => void
  pause: () => Promise<void>
}

export async function replay(codec: Codec, frames: Snapshot[], count: number, driver: Driver) {
  if (!frames.length || count < frames.length) throw Error('Incomplete replay')
  let previous: Snapshot | undefined
  const samples = []
  for (let i = 0; i < count; i++) {
    const index = i % frames.length
    if (driver.hidden()) throw Error('Window hidden during measurement')
    const start = performance.now()
    const payload = await driver.request(index)
    const received = performance.now()
    if (driver.hidden()) throw Error('Window hidden during measurement')
    const value = decode(codec, payload)
    const skipped = codec === 'unchanged' && value === null
    if (skipped && !previous) throw Error('Cannot skip the first snapshot')
    if (!skipped) previous = value as Snapshot
    if (!previous) throw Error('Missing snapshot')
    const ready = performance.now()
    if (!skipped) driver.render(previous)
    const rendered = performance.now()
    samples.push({
      index,
      frame: previous,
      skipped,
      ready: ready - start,
      bridge: received - start,
      decode: ready - received,
      render: rendered - ready,
    })
    if (i + 1 < count) await driver.pause()
  }
  return samples
}

export function verify(codec: Codec, frames: Snapshot[], samples: Awaited<ReturnType<typeof replay>>) {
  if (!frames.length || samples.length < frames.length) throw Error('Incomplete replay')
  for (const [i, row] of samples.entries()) {
    const expected = frames[i % frames.length]
    if (row.index !== i % frames.length || !equal(row.frame, expected)) {
      throw Error(`${codec}: wrong snapshot or order at request ${i}`)
    }
    const skip = codec === 'unchanged' && i > 0 && equal(samples[i - 1].frame, expected)
    if (row.skipped !== skip) throw Error(`${codec}: incorrect skip at request ${i}`)
  }
}
