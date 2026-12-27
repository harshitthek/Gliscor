import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { X } from 'lucide-react'
import type { Settings, Snapshot } from './model'

export const previewTimeout = 4000

export async function previewReply<T>(request: Promise<T>) {
  let timer = 0
  const timeout = new Promise<never>((_, reject) => {
    timer = window.setTimeout(() => reject(new Error('Preview timed out. Try again.')), previewTimeout)
  })
  try {
    return await Promise.race([request, timeout])
  } finally {
    clearTimeout(timer)
  }
}

type Choice = { token: number; name: string }
export type Sample = Pick<Snapshot, 'touches' | 'edge' | 'volume' | 'brightness' | 'feedback'>

function message(reason: unknown) {
  switch (reason) {
    case 'denied':
      return 'Gliscor can’t read this touchpad. You can still replay a swipe.'
    case 'unsupported':
      return 'Gliscor needs one identifiable Type B touchpad. Replay is still available.'
    case 'disconnected':
      return 'Touchpad disconnected. Choose it again or replay a swipe.'
    case 'session':
      return 'Choose the touchpad again in an active session, or replay a swipe.'
    default:
      return 'Touchpad unavailable. Try again or replay a swipe.'
  }
}

export function Touchpad({
  disabled,
  settings,
  sample,
  show,
  report,
}: {
  disabled: boolean
  settings: Settings
  sample: Sample | null
  show: (sample: Sample | null) => void
  report: (error: string) => void
}) {
  const picker = useRef<HTMLDialogElement>(null)
  const [choices, setChoices] = useState<Choice[] | null>(null)
  const [opening, setOpening] = useState(false)
  const generation = useRef(0)
  const current = useRef<number | null>(null)
  const timer = useRef(0)

  const stop = useCallback(() => {
    generation.current++
    clearTimeout(timer.current)
    const token = current.current
    current.current = null
    if (token !== null) void invoke('stop_touchpad', { token }).catch(() => {})
    setOpening(false)
    picker.current?.close()
    show(null)
  }, [show])

  useEffect(() => {
    const blur = () => {
      if (current.current !== null || picker.current?.open) stop()
    }
    const visibility = () => {
      if (document.hidden) blur()
    }
    window.addEventListener('blur', blur)
    window.addEventListener('pagehide', blur)
    document.addEventListener('visibilitychange', visibility)
    return () => {
      window.removeEventListener('blur', blur)
      window.removeEventListener('pagehide', blur)
      document.removeEventListener('visibilitychange', visibility)
      stop()
    }
  }, [stop])

  async function list() {
    const ticket = ++generation.current
    report('')
    setChoices(null)
    picker.current?.showModal()
    try {
      const pads = await previewReply(invoke<Choice[]>('list_touchpads'))
      if (ticket === generation.current) setChoices(pads)
    } catch (error) {
      if (ticket !== generation.current) return
      stop()
      report(message(error))
    }
  }

  async function start(token: number) {
    const ticket = ++generation.current
    current.current = token
    setOpening(true)
    async function poll() {
      if (ticket !== generation.current) return
      try {
        const next = await previewReply(invoke<Sample | null>('poll_touchpad', { token }))
        if (ticket !== generation.current) return
        if (next) show(next)
        timer.current = window.setTimeout(poll, next ? 24 : 40)
      } catch (error) {
        if (ticket !== generation.current) return
        stop()
        report(message(error))
      }
    }
    try {
      await previewReply(invoke('start_touchpad', { token, settings }))
      if (ticket !== generation.current) return
      picker.current?.close()
      setOpening(false)
      show({ touches: [], edge: null, volume: 50, brightness: 50, feedback: 'Lift all fingers to begin.' })
      void poll()
    } catch (error) {
      if (ticket !== generation.current) return
      stop()
      report(message(error))
    }
  }

  return (
    <>
      {sample ? (
        <button className="key apply" onClick={stop}>
          Stop preview
        </button>
      ) : (
        <button className="text" aria-haspopup="dialog" disabled={disabled} onClick={list}>
          Choose touchpad
        </button>
      )}
      <dialog ref={picker} aria-labelledby="pad-title" onCancel={stop}>
        <div className="dialog-heading">
          <h2 id="pad-title">Choose a touchpad</h2>
          <button className="help" aria-label="Cancel selection" onClick={stop}>
            <X size={16} />
          </button>
        </div>
        <p>
          Preview reads only the touchpad you select. Switching windows stops the preview. System levels stay
          unchanged.
        </p>
        {choices?.length ? (
          <div className="pad-choices">
            {choices.map(({ token, name }) => (
              <button className="key" key={token} disabled={opening} onClick={() => start(token)}>
                {name}
              </button>
            ))}
          </div>
        ) : (
          <p role="status">
            {choices
              ? 'No compatible touchpad found. You can still replay a swipe.'
              : 'Looking for touchpads…'}
          </p>
        )}
      </dialog>
    </>
  )
}
