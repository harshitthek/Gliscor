import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'
import { Channel } from '../../frontend/controls'
import { Surface } from '../../frontend/surface'
import type { Snapshot } from '../../frontend/model'
import '../../frontend/style.css'
import { order, replay, verify } from './replay'

const root = createRoot(document.getElementById('root')!)
const progress = document.getElementById('progress')!
const record = (row: object) => invoke('record', { row })
const noop = () => {}

function render(view: Snapshot) {
  const props = {
    view,
    settings: view.settings,
    selected: 'left' as const,
    select: noop,
    update: noop,
    locked: true,
  }
  flushSync(() =>
    root.render(
      <div className="instrument">
        <Channel edge="left" {...props} />
        <Surface {...props} change={noop} demo={false} resize={noop} resizing={null} />
        <Channel edge="right" {...props} />
      </div>
    )
  )
}

async function run() {
  const cases = await invoke<[string, Snapshot[]][]>('corpus')
  await record({ event: 'environment', webview: navigator.userAgent })
  for (const [scenario, [name, frames]] of cases.entries()) {
    for (let round = -1; round < 4; round++) {
      for (const codec of order(Math.max(0, round))) {
        const id = { name, codec, round }
        progress.textContent = [name, codec, round < 0 ? 'Warm-up' : `Run ${round + 1} of 4`].join(' · ')
        render(frames[frames.length - 1])
        await record({ ...id, event: 'start' })
        const start = performance.now()
        const samples = await replay(codec, frames, round < 0 ? frames.length : 48, {
          hidden: () => document.hidden,
          request: index => invoke('sample', { scenario, index, codec }),
          render,
          pause: () => new Promise(resolve => setTimeout(resolve, 40)),
        })
        const elapsed = performance.now() - start
        await record({ ...id, event: 'stop', elapsed })
        // Await the reset after every block, including warm-up. Idle requests all use index 0.
        const metrics = await invoke<[number, number][]>('drain')
        if (metrics.length !== samples.length) throw Error('Missing native measurements')
        verify(codec, frames, samples)
        if (round >= 0) {
          const rows = samples.map(({ frame: _frame, ...s }, i) => ({
            ...s,
            bytes: metrics[i][0],
            encode: metrics[i][1] / 1e6,
          }))
          await record({ ...id, event: 'samples', rows })
        }
      }
    }
  }
}

run()
  .then(() => invoke('finish', { success: true }))
  .catch(async error => {
    progress.textContent = String(error)
    await record({ event: 'error', error: String(error) })
    await invoke('finish', { success: false })
  })
