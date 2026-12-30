import { useCallback, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { CircleAlert, Play, RotateCcw, Settings2, X } from 'lucide-react'
import { Preferences } from './preferences'
import { Touchpad, previewReply, previewTimeout, type Sample } from './touchpad'
import {
  defaults,
  demoEdge,
  emptyZones,
  initial,
  sameSettings,
  type Edge,
  type Settings,
  type Snapshot,
  type Zones,
} from './model'
import { ZoneEditor } from './zones'
import { Surface } from './surface'
import { Channel, Controls } from './controls'
import { Guide, Trial } from './calibration'
import emblem from './mark.svg'
import notices from '../THIRD-PARTY-NOTICES.txt?raw'
import './style.css'

const simulated = isTauri() && '__GLISCOR_REPLAY__' in window
const desktop = isTauri() && !simulated
const linuxPreview = simulated && '__GLISCOR_TOUCHPAD__' in window
type DisplayedRead = { sequence: number; data: Snapshot; revision?: number }

function App() {
  const [baseView, setView] = useState<Snapshot>(initial)
  const [pad, setPad] = useState<Sample | null>(null)
  const view = pad ? { ...baseView, ...pad } : baseView
  const [pending, replacePending] = useState<Settings | null>(null)
  const draftRevision = useRef(0)
  const setPending = useCallback((value: Settings | null) => {
    draftRevision.current++
    replacePending(value)
  }, [])
  const [selected, select] = useState<Edge>('left')
  const [trial, setTrial] = useState<{ side: Edge; both: boolean } | null>(null)
  const [resizing, resize] = useState<Edge | null>(null)
  const [syncing, setSyncing] = useState(false)
  const [previewError, setPreviewError] = useState('')
  const [ready, setReady] = useState(!desktop)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [offline, setOffline] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const preferences = useRef<HTMLDialogElement>(null)
  const [beforeDialog, setBeforeDialog] = useState<Settings | null>(null)
  const version = useRef(0)
  const [pollCycle, setPollCycle] = useState(0)
  const issuedRead = useRef(0)
  const displayedRead = useRef<DisplayedRead>({ sequence: 0, data: initial })

  const readSnapshot = useCallback(async () => {
    const sequence = ++issuedRead.current
    return { sequence, data: await invoke<Snapshot>('snapshot') }
  }, [])

  // The post-acknowledgement read can itself arrive after a poll has seen
  // a tray pause. Never replace that newer view with an older read.
  const displaySnapshot = useCallback((result: DisplayedRead) => {
    const shown = displayedRead.current
    if (result.sequence <= shown.sequence) return shown.data
    // Full replies recreate settings even when only contacts or meter levels changed.
    const data = sameSettings(shown.data.settings, result.data.settings)
      ? { ...result.data, settings: shown.data.settings }
      : result.data
    displayedRead.current = { ...result, data }
    setView(data)
    return data
  }, [])

  // Rust advances preview_epoch when it applies a mode, settings or guide
  // change. A poll during the command can see either side of that change.
  const latestReceipt = useCallback((receipt: Snapshot): DisplayedRead => {
    const shown = displayedRead.current
    return shown.data.preview_epoch >= receipt.preview_epoch
      ? shown
      : { sequence: ++issuedRead.current, data: receipt }
  }, [])

  useEffect(() => {
    if (!desktop) return
    let generation = 0
    let timer = 0
    async function poll() {
      if (document.visibilityState === 'hidden') return
      const started = generation
      const ticket = version.current
      const sequence = ++issuedRead.current
      try {
        const known = displayedRead.current.revision ?? null
        const reply = await invoke<[number, Snapshot] | null>('poll_snapshot', { known })
        if (
          started !== generation ||
          version.current !== ticket ||
          sequence <= displayedRead.current.sequence
        )
          return
        if (reply === null) {
          if (known === null) throw Error('Missing initial snapshot')
          // Even an unchanged poll supersedes an older in-flight read.
          displayedRead.current = { ...displayedRead.current, sequence }
          return
        }
        const [revision, data] = reply
        displaySnapshot({ sequence, data, revision })
        setReady(true)
        setOffline(false)
      } catch {
        if (
          started === generation &&
          version.current === ticket &&
          sequence > displayedRead.current.sequence
        ) {
          // A retry must fetch a full view even if the desktop didn't change.
          displayedRead.current = { ...displayedRead.current, revision: undefined }
          setOffline(true)
        }
      } finally {
        if (started === generation) timer = window.setTimeout(poll, 40)
      }
    }
    function visibilityChanged() {
      // Retire in-flight work and leave no wake-up timer while the window is hidden.
      generation++
      clearTimeout(timer)
      void poll()
    }
    document.addEventListener('visibilitychange', visibilityChanged)
    void poll()
    return () => {
      generation++
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', visibilityChanged)
    }
  }, [pollCycle, displaySnapshot])

  // Read the current state after an acknowledgement. The tray can pause
  // Gliscor while a Preview reply is on its way back to the window.
  const session = view.calibration
  const inGuide = !!session || !!view.zones
  const needsPreview =
    !view.live &&
    !inGuide &&
    (pending && view.preview ? !sameSettings(pending, view.preview) : pending !== view.preview)
  useEffect(() => {
    if (!needsPreview) {
      if (previewError) setPreviewError('')
      return
    }
    if (!desktop || !ready || offline || busy || syncing || previewError) return
    const revision = draftRevision.current
    setSyncing(true)
    version.current++
    previewReply(invoke('preview_settings', { settings: pending }).then(readSnapshot))
      .then(displaySnapshot)
      .catch(() => {
        if (revision === draftRevision.current)
          setPreviewError('Preview couldn’t update. Retry to test these settings.')
      })
      .finally(() => {
        version.current++
        setSyncing(false)
      })
  }, [ready, offline, busy, syncing, needsPreview, pending, previewError, readSnapshot, displaySnapshot])

  async function commit(save: boolean, recover = false) {
    if (!desktop || !ready || busy || syncing || resizing || needsPreview || inGuide) return
    setBusy(true)
    setError('')
    version.current++
    try {
      const next = save
        ? await invoke<Snapshot>('save_settings', { settings: pending ?? view.settings, recover })
        : await invoke<Snapshot>('set_live', { live: !view.live })
      setOffline(false)
      displaySnapshot(latestReceipt(next))
      setTrial(null)
      if (save) setPending(null)
      preferences.current?.close()
    } catch (err) {
      setError(String(err))
      // A pause can take effect even when saving the startup mode fails.
      // Read the actual mode without waiting on a pre-pause snapshot.
      setPollCycle(cycle => cycle + 1)
    } finally {
      version.current++
      setBusy(false)
    }
  }

  // Keep the form independent of contact positions and changing meter levels.
  const saved = view.settings
  const update = useCallback(
    (settings: Settings) => {
      setTrial(null)
      if (!desktop) setView(prev => ({ ...prev, settings, touches: [], edge: null }))
      else setPending(sameSettings(saved, settings) ? null : settings)
      setPreviewError('')
      setError('')
    },
    [saved, setPending]
  )

  const guideBlocked = !desktop || view.live || busy || syncing || !!resizing || needsPreview
  const epoch = view.preview_epoch
  const changeGuide = useCallback(
    async (
      request: { side: Edge | null } | { options: Zones | null },
      suggestion?: Settings,
      keepError = false
    ) => {
      if (guideBlocked) return
      setBusy(true)
      if (!keepError) setError('')
      version.current++
      try {
        const deadline = Date.now() + previewTimeout
        const command = 'side' in request ? 'calibrate' : 'preview_zones'
        const reply = invoke<Snapshot>(command, { ...request, epoch, deadline })
        const result = await previewReply(
          reply.then(receipt => {
            if (!suggestion) return readSnapshot()
            // Try closes the native session. Adopt its receipt without requiring a
            // second read, while honoring a newer session already seen by polling.
            return latestReceipt(receipt)
          })
        )
        const next = displaySnapshot(result)
        setOffline(false)
        if (next.preview_epoch !== epoch + 1) return
        if ('side' in request && request.side) select(request.side)
        if (suggestion && !next.calibration && !next.zones && !next.live) {
          update(suggestion)
          if (session) setTrial({ side: session.side, both: !!trial && trial.side !== session.side })
        }
      } catch (err) {
        setError(String(err))
        setPollCycle(cycle => cycle + 1)
      } finally {
        version.current++
        setBusy(false)
      }
    },
    [guideBlocked, epoch, readSnapshot, latestReceipt, displaySnapshot, update, session, trial]
  )
  const startCalibration = useCallback(() => changeGuide({ side: selected }), [changeGuide, selected])

  function calibrate(side: Edge | null, suggestion?: Settings) {
    return changeGuide({ side }, suggestion)
  }

  const retryPreview = previewError && !offline ? () => setPreviewError('') : undefined
  const problem = offline
    ? 'Cannot reach the desktop app.'
    : previewError ||
      error ||
      (view.recovery ? 'Saved settings unavailable. Using Preview.' : view.command_error || view.error)
  const status = pad
    ? 'Touchpad Preview'
    : simulated
      ? 'Simulated Preview'
      : !desktop
        ? 'Mouse demo'
        : offline
          ? 'Disconnected'
          : view.status
  const connected = !!pad || (desktop && !offline && view.status === 'Touchpad connected')
  const locked = busy || !ready || offline || !!pad
  const waiting = locked || !!resizing || syncing || needsPreview || inGuide
  const settings = pending ?? view.settings
  useEffect(() => {
    if (!simulated || !busy) return
    const tuning = settings[selected]
    const action = tuning.action
    let cancelled = false
    let frame = 0
    function stop() {
      cancelled = true
      cancelAnimationFrame(frame)
      setView(prev => ({ ...prev, touches: [], edge: null }))
      setBusy(false)
    }
    function visibility() {
      if (document.hidden) stop()
    }
    // A single short series per click. Slow displays skip samples instead of
    // accumulating a queue of React updates or extending the gesture.
    async function run() {
      if (document.hidden || action === 'off') return stop()
      try {
        const { x, levels } = await previewReply(
          invoke<{ x: number; levels: number[] }>('replay_swipe', { side: selected, tuning })
        )
        if (cancelled) return
        if (
          !Number.isFinite(x) ||
          demoEdge(x, settings) !== selected ||
          !Array.isArray(levels) ||
          levels.length !== 31 ||
          levels[0] !== 50 ||
          !levels.every(n => Number.isInteger(n) && n >= 0 && n <= 100)
        )
          throw Error()
        const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches
        let start: number | undefined
        let previous = -1
        function draw(now: number) {
          start ??= now
          const index = reduce ? 30 : Math.min(30, Math.floor((now - start) / 16))
          if (index !== previous) {
            previous = index
            setView(prev => ({
              ...prev,
              [action]: levels[index],
              edge: selected,
              touches: [{ id: 1, x, y: 0.75 - index / 60 }],
            }))
          }
          if (index === 30) stop()
          else frame = requestAnimationFrame(draw)
        }
        frame = requestAnimationFrame(draw)
      } catch {
        if (cancelled) return
        setError('Swipe replay failed. Try again.')
        stop()
      }
    }
    document.addEventListener('visibilitychange', visibility)
    void run()
    return () => {
      cancelled = true
      cancelAnimationFrame(frame)
      document.removeEventListener('visibilitychange', visibility)
    }
  }, [busy, selected, settings])
  // Both displays must describe the same acknowledged rules. Live still
  // reports the saved settings while the user edits an unapplied draft.
  const holdNotice = offline
    ? 'Hold status unavailable'
    : !view.live && (needsPreview || syncing)
      ? previewError
        ? 'Preview unavailable'
        : 'Updating Preview…'
      : ''
  const display = offline
    ? { ...view, touches: [], edge: null, hold_ready: false }
    : holdNotice
      ? { ...view, hold_ready: false }
      : view
  const controls = { settings, update, locked: locked || !!resizing || inGuide, selected, select }
  const tip = pad
    ? pad.feedback || 'Swipe along an edge. System levels stay unchanged.'
    : simulated
      ? settings[selected].action === 'off'
        ? 'Choose an action to replay this edge.'
        : 'Drag a strip or replay an upward swipe from 50%. System levels stay unchanged.'
      : !desktop
        ? 'Drag either strip to test it.'
        : view.live
          ? 'Swipes adjust Windows, even when minimized.'
          : 'Slide a finger along either edge to try it.'
  const hint = view.zones
    ? 'Keep zones to preview your draft. Done or Esc discards these edits.'
    : session
      ? settings.linked
        ? 'Changing this edge will unlink it. The other edge keeps its tuning.'
        : 'Calibration stays in Preview. Apply changes to save.'
      : pending
        ? view.live
          ? 'Unsaved changes. Live uses saved settings.'
          : syncing || needsPreview
            ? 'Updating Preview…'
            : 'Previewing unsaved changes.'
        : tip

  return (
    <main>
      <header>
        <h1>
          <img src={emblem} width="44" height="44" alt="" />
          Gliscor
        </h1>
        <span className={'status' + (connected ? ' connected' : '')}>
          <i />
          {status}
        </span>
        {simulated && (
          <button
            className="key"
            disabled={waiting || !!view.touches.length || settings[selected].action === 'off'}
            title={'Replay an upward swipe on the ' + selected + ' edge from 50%'}
            onClick={() => {
              setError('')
              setBusy(true)
            }}
          >
            <Play aria-hidden size={15} />
            Replay swipe
          </button>
        )}
        {desktop && (
          <div className="mode" role="group" aria-label="System controls">
            <button
              aria-pressed={!view.live}
              title="Preview gestures without changing Windows"
              disabled={waiting}
              onClick={() => view.live && commit(false)}
            >
              Preview
            </button>
            <button
              aria-pressed={view.live}
              title="Use gestures to control Windows"
              disabled={waiting || view.recovery || (!!pending && !view.live)}
              onClick={() => !view.live && commit(false)}
            >
              Live
            </button>
          </div>
        )}
        {desktop && (
          <button
            className="help"
            aria-label="Windows settings"
            disabled={waiting}
            onClick={() => {
              setBeforeDialog(pending)
              setError('')
              preferences.current?.showModal()
            }}
          >
            <Settings2 aria-hidden size={17} />
          </button>
        )}
        <button
          className="help"
          aria-label="About Gliscor"
          title="How to use Gliscor"
          disabled={inGuide}
          onClick={() => dialog.current?.showModal()}
        >
          ?
        </button>
      </header>
      {view.zones ? (
        <ZoneEditor
          zones={view.zones}
          view={view}
          locked={busy}
          keep={() => changeGuide({ options: null }, { ...settings, zones: view.zones!.options })}
          change={(options, deferred) => changeGuide({ options }, undefined, deferred)}
        />
      ) : (
        <>
          <div className="instrument">
            <Channel edge="left" view={view} {...controls} />
            <Surface
              view={display}
              demo={!desktop && !busy && !pad}
              change={setView}
              {...controls}
              locked={locked}
              resizing={resizing}
              resize={resize}
            />
            <Channel edge="right" view={view} {...controls} />
          </div>
          {session ? (
            <Guide
              session={session}
              settings={settings}
              start={calibrate}
              locked={busy}
              finish={suggestion => calibrate(null, suggestion)}
            />
          ) : trial && !view.live ? (
            <Trial
              {...trial}
              saved={view.settings}
              settings={settings}
              start={calibrate}
              locked={waiting}
              feedback={view.feedback}
              done={() => setTrial(null)}
            />
          ) : (
            <Controls
              {...controls}
              waiting={waiting}
              calibrate={desktop && !view.live ? startCalibration : undefined}
            />
          )}
        </>
      )}
      <footer>
        <div className={'note' + (problem ? ' error' : '')} role="status">
          {problem && <CircleAlert size={16} />}
          <span>{problem || hint}</span>
        </div>
        {retryPreview && (
          <button className="text" disabled={locked} onClick={retryPreview}>
            Retry
          </button>
        )}
        {linuxPreview && (
          <Touchpad
            disabled={waiting || !!view.touches.length}
            settings={settings}
            sample={pad}
            show={setPad}
            report={setError}
          />
        )}
        {desktop && !view.live && !inGuide && !trial && !view.recovery && (
          <button
            className="text try-zones"
            disabled={waiting}
            onClick={() => changeGuide({ options: settings.zones ?? emptyZones })}
          >
            Try zones
          </button>
        )}
        {inGuide || pad ? null : view.recovery ? (
          <button
            className="key apply"
            disabled={waiting}
            onClick={() => {
              setBeforeDialog(pending)
              preferences.current?.showModal()
            }}
          >
            Recover settings
          </button>
        ) : pending ? (
          <div className="buttons">
            <button
              className="text"
              disabled={busy || !!resizing}
              onClick={() => {
                setTrial(null)
                setPending(null)
                setError('')
                setPreviewError('')
              }}
            >
              Discard
            </button>
            <button className="key apply" disabled={waiting} onClick={() => commit(true)}>
              Apply changes
            </button>
          </div>
        ) : (
          <button className="text" disabled={waiting} onClick={() => update(defaults)}>
            <RotateCcw size={14} />
            Restore defaults
          </button>
        )}
      </footer>
      {desktop && (
        <Preferences
          dialog={preferences}
          {...controls}
          view={display}
          holdNotice={holdNotice}
          saving={busy}
          canApply={!waiting}
          retryPreview={retryPreview}
          error={offline ? 'Cannot reach the desktop app.' : previewError || error}
          changed={!!pending}
          save={() => commit(true, view.recovery)}
          cancel={() => {
            setPending(beforeDialog)
            setPreviewError('')
            setError('')
            preferences.current?.close()
          }}
        />
      )}
      <dialog ref={dialog} aria-labelledby="about-title">
        <div className="dialog-heading">
          <img src={emblem} width="36" height="36" alt="" />
          <h2 id="about-title">Using Gliscor</h2>
          <button className="help" aria-label="Close" onClick={() => dialog.current?.close()}>
            <X size={16} />
          </button>
        </div>
        {simulated && (
          <p>
            Pick an edge and choose <b>Replay swipe</b> to compare settings. Each replay moves halfway up the
            pad starting at 50%. You can also drag either strip with the mouse. Closing the window resets your
            changes.
          </p>
        )}
        {linuxPreview ? (
          <p>
            Choose a touchpad to preview physical swipes. Switching windows stops the preview. You can still
            use simulated swipes if access is denied.
          </p>
        ) : (
          simulated && (
            <p>
              Preview uses simulated swipes. Gliscor does not read touchpad devices or change system levels.
            </p>
          )
        )}
        {desktop && (
          <p>
            Start with one finger inside an edge and slide up or down. A click or a second finger cancels the
            swipe until you lift. The pointer can still move.
          </p>
        )}
        {desktop && (
          <p>
            <b>Preview</b> lets you try gestures without changing Windows. Choose <b>Live</b> to read and
            adjust the default audio output and your laptop display. A dash means Windows hasn’t reported a
            level.
          </p>
        )}
        <p>
          Drag a boundary or select a side and use the arrow keys. Link copies the selected side’s tuning to
          both edges. Swap actions leaves the tuning in place.
        </p>
        {desktop && (
          <p>
            In Preview, pick an edge and choose Calibrate. Try three swipes and set how many points each
            should change. Switching windows stops collection. Apply changes to save.
          </p>
        )}
        {desktop && (
          <p>
            Choose <b>Try zones</b> in Preview to assign media controls or a shortcut. Swipe 16% of the pad
            width for one track. Choose <b>Keep zones</b>, then <b>Apply changes</b>. In Live, shortcuts go to
            the active app and playback controls go to the current Windows media session.
          </p>
        )}
        {desktop && (
          <p>
            Minimize Gliscor to keep it running. Switch back to Preview from the tray, or close the window to
            quit. Windows settings can restore the previous mode at startup.
          </p>
        )}
        <details>
          <summary>Open source notices</summary>
          <pre>{notices}</pre>
        </details>
      </dialog>
    </main>
  )
}
createRoot(document.getElementById('root')!).render(<App />)
