import { useEffect, useRef, useState } from 'react'
import type { Shortcut } from './model'

const range = (start: number, count: number) => Array.from({ length: count }, (_, i) => start + i)
const keys = [...range(65, 26), ...range(48, 10), ...range(37, 4), ...range(112, 12)]

function keyName(key: number) {
  if (key >= 112) return 'F' + (key - 111)
  if (key >= 37 && key <= 40) return ['Left', 'Up', 'Right', 'Down'][key - 37]
  return String.fromCharCode(key)
}

export function chordName(chord: Shortcut) {
  return [chord.ctrl ? 'Ctrl' : 'Alt', chord.shift && 'Shift', chord.key && keyName(chord.key)]
    .filter(Boolean)
    .join(' + ')
}

export function ShortcutEditor({
  side,
  initial,
  close,
}: {
  side: string
  initial?: Shortcut
  close: (value?: Shortcut | null) => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [chord, setChord] = useState<Shortcut>(initial ?? { ctrl: true, alt: false, shift: false, key: 0 })
  const reserved = chord.alt && chord.key === 115
  const valid = keys.includes(chord.key) && !reserved && chord.ctrl !== chord.alt
  useEffect(() => {
    const el = dialog.current!
    el.showModal()
    return () => el.close()
  }, [])

  return (
    <dialog
      className="shortcut-editor"
      ref={dialog}
      aria-labelledby="shortcut-title"
      onCancel={e => {
        e.preventDefault()
        close()
      }}
    >
      <h2 id="shortcut-title">{side} shortcut</h2>
      <output aria-live="polite">
        {chordName(chord)}
        {!chord.key && ' + …'}
      </output>
      <div className="chord-fields">
        <label>
          Modifier
          <select
            value={chord.ctrl ? 'ctrl' : 'alt'}
            onChange={e =>
              setChord({
                ...chord,
                ctrl: e.target.value === 'ctrl',
                alt: e.target.value === 'alt',
              })
            }
          >
            <option value="ctrl">Ctrl</option>
            <option value="alt">Alt</option>
          </select>
        </label>
        <label>
          Key
          <select value={chord.key} onChange={e => setChord({ ...chord, key: Number(e.target.value) })}>
            <option value={0}>Choose a key</option>
            {keys.map(key => (
              <option key={key} value={key}>
                {keyName(key)}
              </option>
            ))}
          </select>
        </label>
        <label className="direction">
          <input
            type="checkbox"
            checked={chord.shift}
            onChange={e => setChord({ ...chord, shift: e.target.checked })}
          />
          Shift
        </label>
      </div>
      <p role="status">
        {reserved
          ? 'Alt + F4 closes a window. Choose another key.'
          : 'In Live, swipe either way to send this shortcut once to the active app. Lift to repeat.'}
      </p>
      <div className="buttons">
        <button className="text" onClick={() => close(null)}>
          Clear
        </button>
        <button className="text" onClick={() => close()}>
          Cancel
        </button>
        <button className="key apply" disabled={!valid} onClick={() => close(chord)}>
          Preview shortcut
        </button>
      </div>
    </dialog>
  )
}
