import type { RefObject } from 'react'
import { X } from 'lucide-react'
import { CursorControls } from './cursor'
import type { Settings, Snapshot } from './model'

type Props = {
  dialog: RefObject<HTMLDialogElement | null>
  settings: Settings
  view: Snapshot
  holdNotice: string
  update: (s: Settings) => void
  locked: boolean
  saving: boolean
  canApply: boolean
  retryPreview?: () => void
  changed: boolean
  error: string
  save: () => void
  cancel: () => void
}

export function Preferences({
  dialog,
  settings,
  view,
  holdNotice,
  update,
  locked,
  saving,
  canApply,
  retryPreview,
  changed,
  error,
  save,
  cancel,
}: Props) {
  function toggle(key: 'startup' | 'remember_live' | 'indicator' | 'hold', title: string, note: string) {
    const unavailable = key === 'hold' && view.live && !view.hold_available && !settings.hold
    return (
      <label className="preference direction">
        <span>
          {title}
          <small>{note}</small>
        </span>
        <input
          type="checkbox"
          role="switch"
          checked={settings[key]}
          aria-label={title}
          disabled={locked || unavailable}
          onChange={e => update({ ...settings, [key]: e.target.checked })}
        />
      </label>
    )
  }

  return (
    <dialog
      ref={dialog}
      className="preferences"
      aria-labelledby="preferences-title"
      onCancel={e => {
        e.preventDefault()
        if (!saving) cancel()
      }}
    >
      <div className="dialog-heading">
        <h2 id="preferences-title">Windows settings</h2>
        <button className="help" disabled={saving} aria-label="Close settings" onClick={cancel}>
          <X size={16} />
        </button>
      </div>
      {view.recovery && (
        <p role="alert">
          Gliscor couldn’t read the saved settings. Stay in Preview or back up the old file and save these
          settings.
        </p>
      )}
      {toggle('indicator', 'Show level on screen', 'Show volume, mute and brightness while using Live.')}
      {toggle(
        'hold',
        'Hold pointer during swipes',
        !view.live
          ? view.hold_available
            ? 'Try a swipe here. The pointer stays free in Preview.'
            : 'You can try this in Preview. Live needs an identifiable touchpad.'
          : view.hold_available
            ? 'Lift your finger or press Esc to release the pointer.'
            : 'Paused until Windows can distinguish the touchpad from other pointers.'
      )}
      {settings.hold && (
        <CursorControls
          settings={settings}
          view={view}
          holdNotice={holdNotice}
          update={update}
          locked={locked}
        />
      )}
      <label className="preference quiet">
        <span>
          Pause after typing <output>{settings.typing_ms ? settings.typing_ms + ' ms' : 'Off'}</output>
          <small>Ignore new touches during this interval. Gliscor keeps only the last keypress time.</small>
        </span>
        <input
          type="range"
          aria-label="Pause after typing"
          min={0}
          max={1500}
          step={50}
          aria-valuetext={settings.typing_ms ? settings.typing_ms + ' milliseconds' : 'Off'}
          disabled={locked}
          value={settings.typing_ms}
          onChange={e => update({ ...settings, typing_ms: e.target.valueAsNumber })}
        />
      </label>
      {toggle('startup', 'Start at sign-in', 'Open this copy of Gliscor when you sign in to Windows.')}
      {toggle(
        'remember_live',
        'Remember Live mode',
        'Start in the last mode you used. Switching to Preview also pauses the next launch.'
      )}
      <div className="buttons">
        {error && <p role="alert">{error}</p>}
        <button className="text" disabled={saving} onClick={cancel}>
          Cancel
        </button>
        {retryPreview && (
          <button className="text" disabled={locked} onClick={retryPreview}>
            Retry
          </button>
        )}
        <button className="key apply" disabled={!canApply || (!view.recovery && !changed)} onClick={save}>
          {view.recovery ? 'Back up and replace' : 'Apply changes'}
        </button>
      </div>
    </dialog>
  )
}
