"""Run with python -B tests-web/desktop_ui.py after npm run build.

Requires an existing Python Playwright installation and Microsoft Edge.
Serve only the local bundle and intercept Tauri calls before the app starts.
"""

import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import Browser, Locator, expect, sync_playwright


DIST = Path(__file__).resolve().parents[1] / "dist"
ORIGIN = "http://gliscor.test"
BRIDGE = """
window.isTauri = true;
window.state = {
  settings: {
    left: {action: 'brightness', width: 12, sensitivity: 3, reverse: false},
    right: {action: 'volume', width: 12, sensitivity: 3, reverse: false},
    linked: false, startup: false, remember_live: false, indicator: true,
    hold: false, typing_ms: 0},
  preview: null, calibration: null, zones: null, preview_epoch: 0, feedback: null,
  status: 'Touchpad connected', live: true, reading: false, volume: 40,
  brightness: 70, muted: false, hold_available: false, hold_ready: false, recovery: false,
  touches: [], edge: null, error: null
};
window.writes = [];
window.drafts = [];
window.polls = {full: 0, skipped: 0, revision: 0};
window.__TAURI_INTERNALS__ = {invoke: async (cmd, args) => {
  if (cmd === 'poll_snapshot') {
    if (window.offline) throw Error('Disconnected');
    const json = JSON.stringify(state);
    if (json !== polls.json) {
      polls.json = json;
      polls.revision++;
    } else if (args.known === polls.revision) {
      polls.skipped++;
      return null;
    }
    polls.full++;
    return [polls.revision, structuredClone(state)];
  }
  if (cmd === 'snapshot') {
    if (window.offline) throw Error('Disconnected');
    return structuredClone(state);
  }
  if (cmd === 'calibrate' || cmd === 'preview_zones') {
    if (state.live) throw 'Already live';
    if (args.epoch !== state.preview_epoch || !(args.deadline > Date.now())) throw 'Expired request';
    if (cmd === 'calibrate') {
      if (state.zones) throw 'Close the zone preview first';
      state.calibration = args.side ? {side: args.side, samples: [], message: null} : null;
    } else {
      if (state.calibration) throw 'Finish calibration first';
      const options = args.options;
      const tuning = (state.preview || state.settings).right;
      // A subset of the native map. Deliberately use a nonstandard height
      // to catch a renderer that duplicates the recognizer's geometry.
      state.zones = options && {options, active: null, corner: null, media: null, regions: [
        {strip:'right', segment:'upper', axis:'vertical', tuning,
         x:100-tuning.width, y:0, width:tuning.width, height:50},
        {strip:'right', segment:'lower', axis:'vertical', tuning:{...tuning, action:options.lower_right},
         x:100-tuning.width, y:50, width:tuning.width, height:50},
        {strip:'top', segment:'whole', axis:'horizontal', tuning:{...tuning, action:options.top},
         x:0, y:0, width:100, height:13}
      ]};
    }
    state.preview_epoch++;
    state.feedback = null;
    return structuredClone(state);
  }
  if (state.calibration || state.zones) throw 'Close the guide first';
  if (cmd === 'preview_settings') {
    if (state.live) throw 'Already live';
    drafts.push(args.settings);
    if (window.failPreview) throw 'Preview unavailable';
    state.preview = args.settings;
    return structuredClone(state);
  }
  writes.push([cmd, args]);
  if (cmd === 'set_live') {
    if (args.live && state.preview) throw 'Resolve the draft first';
    state.live = args.live;
    state.preview = null;
  }
  else if (cmd === 'save_settings') {
    if (window.failSave) throw 'Could not save settings';
    state.settings = args.settings;
    state.preview = null;
    if (args.recover) state.recovery = false;
  } else throw Error('Unexpected command ' + cmd);
  // Both commands call Runtime::configure before returning a snapshot.
  state.preview_epoch++;
  return structuredClone(state);
}};
"""


def serve(route):
    url = urlsplit(route.request.url)
    path = (DIST / (url.path.lstrip("/") or "index.html")).resolve()
    if url.netloc != "gliscor.test" or not path.is_relative_to(DIST) or not path.is_file():
        return route.abort()
    route.fulfill(path=path)


class DesktopUI(unittest.TestCase):
    browser: Browser

    @classmethod
    def setUpClass(cls):
        if not (DIST / "index.html").exists():
            raise RuntimeError("Build the frontend first with npm run build")
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(channel="msedge", headless=True)
        cls.addClassCleanup(cls.browser.close)

    def setUp(self):
        self.page = self.browser.new_page(viewport={"width": 920, "height": 630})
        self.addCleanup(self.page.close)
        self.page.route("**/*", serve)
        self.page.set_default_navigation_timeout(45000)
        self.page.set_default_timeout(10000)

    def open_desktop(self):
        self.page.add_init_script(BRIDGE)
        self.page.goto(ORIGIN)
        self.levels = self.page.locator(".channel output")
        expect(self.levels).to_have_text(["70%", "40%"])

    def button(self, name):
        return self.page.get_by_role("button", name=name, exact=True)

    def open_simulated(self, setup=""):
        self.page.add_init_script(
            """
        window.isTauri = true;
        window.__GLISCOR_REPLAY__ = true;
        window.calls = [];
        window.trial = ({side, tuning}) => ({
          x: side === 'left' ? 0.06 : 0.94,
          levels: Array.from({length: 31}, (_, i) => 50 + (tuning.reverse ? -i : i))
        });
        window.__TAURI_INTERNALS__ = {invoke: async (cmd, args) => {
          calls.push([cmd, args]);
          if (cmd !== 'replay_swipe') throw Error(cmd);
          return trial(args);
        }};
        """
            + setup
        )
        self.page.goto(ORIGIN)
        expect(self.page.locator(".status")).to_have_text("Simulated Preview")
        self.levels = self.page.locator(".channel output")
        return self.button("Replay swipe")

    def open_touchpad_picker(self, setup=""):
        self.page.set_viewport_size({"width": 640, "height": 490})
        play = self.open_simulated(
            """
            window.__GLISCOR_TOUCHPAD__ = true;
            window.pads = [{token: 4, name: 'Desk pad'}, {token: 17, name: 'Built-in pad'}];
            window.point = {volume: 71, brightness: 50, edge: 'left', feedback: null,
                            touches: [{id: 0, x: .04, y: .3}]};
            window.readPad = () => point;
            window.startPad = () => {};
            window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
              calls.push([cmd, args]);
              if (cmd === 'list_touchpads') return pads;
              if (cmd === 'start_touchpad') return startPad();
              if (cmd === 'poll_touchpad') return readPad();
              if (cmd === 'stop_touchpad') return;
              if (cmd === 'replay_swipe') return trial(args);
              throw Error(cmd);
            };
            """
            + setup
        )
        self.assertEqual(self.page.evaluate("calls"), [])
        self.assertTrue(self.page.evaluate("document.documentElement.scrollWidth <= innerWidth"))
        self.button("Choose touchpad").click()
        expect(self.page.get_by_role("dialog")).to_be_visible()
        return play

    def test_linux_denied_access_explains_failure_and_replay_still_works(self):
        play = self.open_touchpad_picker("startPad = () => {throw 'denied'}")
        self.button("Built-in pad").click()
        expect(self.page.locator(".note")).to_contain_text("can’t read this touchpad")
        expect(play).to_be_enabled()
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        self.assertNotIn("poll_touchpad", self.page.evaluate("calls.map(c => c[0])"))

    def test_linux_empty_picker_can_be_dismissed_without_opening_input(self):
        play = self.open_touchpad_picker("pads = []")
        expect(self.page.get_by_role("dialog")).to_contain_text("No compatible touchpad")
        self.page.keyboard.press("Escape")
        expect(self.page.get_by_role("dialog")).to_have_count(0)
        expect(play).to_be_enabled()
        self.assertEqual(self.page.evaluate("calls.map(c => c[0])"), ["list_touchpads"])

    def test_linux_preview_reads_only_the_chosen_token_and_stops_on_blur(self):
        play = self.open_touchpad_picker()
        self.button("Built-in pad").click()
        expect(self.levels).to_have_text(["71%", "50%"])
        expect(play).to_be_disabled()
        expect(self.button("Live")).to_have_count(0)
        expect(self.page.locator(".contact")).to_have_count(1)
        self.page.evaluate("window.dispatchEvent(new Event('blur'))")
        expect(self.page.locator(".contact")).to_have_count(0)
        expect(play).to_be_enabled()
        expect(self.levels).to_have_text(["50%", "50%"])
        self.assertEqual(self.page.evaluate("calls.at(-1)"), ["stop_touchpad", {"token": 17}])
        self.assertTrue(self.page.evaluate("calls.slice(1).every(([,args]) => args.token === 17)"))

    def test_linux_crosshair_tracks_the_contact_without_expanding_the_pad(self):
        self.open_touchpad_picker()
        self.button("Desk pad").click()
        for width, height, x, y in [(640, 490, 0.04, 0.30), (920, 630, 0.94, 0.70)]:
            self.page.set_viewport_size({"width": width, "height": height})
            self.page.evaluate("([x,y]) => point = {...point, touches: [{id: 0, x, y}]}", [x, y])
            expect(self.page.locator(".coords")).to_contain_text(f"X {x * 100:.1f}% Y {y * 100:.1f}%")
            geometry = self.page.locator(".pad").evaluate("""pad => {
                const scan = pad.querySelector('.scan');
                const h = getComputedStyle(scan, '::before'), v = getComputedStyle(scan, '::after');
                const {width, height} = pad.getBoundingClientRect();
                return [pad.scrollWidth - pad.clientWidth, pad.scrollHeight - pad.clientHeight,
                    parseFloat(h.width) / width, parseFloat(v.height) / height,
                    parseFloat(v.left) / width, parseFloat(h.top) / height];
            }""")
            self.assertEqual(geometry[:2], [0, 0])
            for actual, expected in zip(geometry[2:], [1, 1, x, y], strict=True):
                self.assertAlmostEqual(actual, expected, places=3)

    def count_form_reads(self):
        self.page.evaluate("""() => {
          window.reads = 0;
          for (const field of document.querySelectorAll('.assignment select, .fader input')) {
            const key = field.tagName === 'SELECT' ? 'options' : 'value';
            const descriptor = Object.getOwnPropertyDescriptor(field, key) ||
              Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), key);
            Object.defineProperty(field, key, {...descriptor, get() {
              reads++;
              return descriptor.get.call(this);
            }});
          }
        }""")

    def test_linux_contact_updates_skip_unchanged_form_fields_until_stop(self):
        self.open_touchpad_picker()
        self.button("Desk pad").click()
        expect(self.levels).to_have_text(["71%", "50%"])
        self.count_form_reads()
        self.page.evaluate("point = {...point, volume: 81}")
        expect(self.levels).to_have_text(["81%", "50%"])
        self.assertEqual(self.page.evaluate("reads"), 0)
        self.button("Stop preview").click()
        self.page.get_by_label("Left edge", exact=True).select_option("off")
        expect(self.button("Replay swipe")).to_be_disabled()

    def test_linux_unplug_returns_to_simulation_and_discards_old_contacts(self):
        play = self.open_touchpad_picker()
        self.button("Desk pad").click()
        expect(self.page.locator(".contact")).to_have_count(1)
        self.page.evaluate("() => {readPad = () => {throw 'disconnected'}}")
        expect(self.page.locator(".note")).to_contain_text("disconnected")
        expect(self.page.locator(".contact")).to_have_count(0)
        expect(play).to_be_enabled()

    def test_linux_stop_discards_late_poll_while_replay_is_available(self):
        play = self.open_touchpad_picker("readPad = () => new Promise(resolve => window.reply = resolve)")
        self.button("Desk pad").click()
        self.page.wait_for_function("typeof reply === 'function'")
        self.button("Stop preview").click()
        self.page.evaluate("reply(point)")
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        expect(self.page.locator(".contact")).to_have_count(0)
        self.assertEqual(self.page.evaluate("calls.filter(c => c[0] === 'poll_touchpad').length"), 1)

    def test_linux_session_change_retires_the_reader_until_reselection(self):
        play = self.open_touchpad_picker()
        self.button("Built-in pad").click()
        expect(self.page.locator(".contact")).to_have_count(1)
        self.page.evaluate("() => {readPad = () => {throw 'session'}}")
        expect(self.page.locator(".note")).to_contain_text("Choose the touchpad again")
        expect(self.page.locator(".contact")).to_have_count(0)
        expect(play).to_be_enabled()
        expect(self.levels).to_have_text(["50%", "50%"])
        self.assertEqual(self.page.evaluate("calls.at(-1)"), ["stop_touchpad", {"token": 17}])
        self.page.evaluate("() => {pads = [{token: 18, name: 'Built-in pad'}]; readPad = () => point}")
        self.button("Choose touchpad").click()
        self.button("Built-in pad").click()
        expect(self.page.locator(".contact")).to_have_count(1)
        self.assertEqual(self.page.evaluate("calls.at(-1)"), ["poll_touchpad", {"token": 18}])

    def test_simulated_uses_one_request_and_never_polls_or_writes(self):
        self.page.set_viewport_size({"width": 640, "height": 490})
        play = self.open_simulated()
        expect(self.button("Choose touchpad")).to_have_count(0)
        expect(self.button("Live")).to_have_count(0)
        expect(self.button("Windows settings")).to_have_count(0)
        self.assertTrue(self.page.evaluate("document.documentElement.scrollWidth <= innerWidth"))
        self.button("About Gliscor").click()
        help_text = " ".join(self.page.locator("dialog p").all_text_contents())
        self.assertNotIn("Windows", help_text)
        self.assertNotIn("Linux", help_text)
        self.assertIn("simulated swipes", help_text)
        self.button("Close").click()
        self.assertEqual(self.page.evaluate("calls"), [])
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        expect(play).to_be_enabled()
        expect(self.page.locator(".contact")).to_have_count(0)
        self.page.wait_for_timeout(160)
        self.assertEqual(
            self.page.evaluate("calls"),
            [
                [
                    "replay_swipe",
                    {
                        "side": "left",
                        "tuning": {"action": "volume", "sensitivity": 3, "reverse": False, "width": 12},
                    },
                ]
            ],
        )

    def test_simulated_reduced_motion_uses_right_edge_settings_and_skips_intermediate_frames(self):
        self.page.emulate_media(reduced_motion="reduce")
        play = self.open_simulated()
        self.button("Right edge").click()
        self.page.get_by_label("Right edge", exact=True).select_option("off")
        expect(play).to_be_disabled()
        self.page.get_by_label("Right edge", exact=True).select_option("brightness")
        self.page.get_by_role("switch").click()
        self.page.evaluate("""() => {
          window.moving = false;
          new MutationObserver(() => { if (document.querySelector('.contact')) moving = true; })
            .observe(document.body, {subtree: true, childList: true});
        }""")
        play.click()
        expect(self.levels).to_have_text(["50%", "20%"])
        self.assertFalse(self.page.evaluate("moving"))
        self.assertEqual(self.page.evaluate("calls[0][1].side"), "right")
        self.assertTrue(self.page.evaluate("calls[0][1].tuning.reverse"))

    def test_simulated_hidden_window_ignores_an_old_reply_after_retry(self):
        play = self.open_simulated("""
        window.normalTrial = trial;
        window.trial = () => new Promise(resolve => window.complete = resolve);
        """)
        play.click()
        self.page.wait_for_function("typeof complete === 'function'")
        expect(play).to_be_disabled()
        self.page.evaluate("""() => {
          Object.defineProperty(document, 'hidden', {configurable: true, value: true});
          document.dispatchEvent(new Event('visibilitychange'));
          delete document.hidden;
          window.trial = normalTrial;
        }""")
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        self.page.evaluate("complete({x: .06, levels: [50, ...Array(30).fill(0)]})")
        self.page.wait_for_timeout(120)
        expect(self.levels).to_have_text(["80%", "50%"])
        self.assertEqual(self.page.evaluate("calls.length"), 2)

    def test_simulated_hide_discards_a_drag_even_when_mouse_up_never_arrives(self):
        play = self.open_simulated()
        pad = self.page.locator(".pad")
        box = pad.bounding_box()
        if box is None:
            self.fail("Touchpad is hidden")
        x = box["x"] + 0.05 * box["width"]
        mouse = self.page.mouse
        mouse.move(x, box["y"] + 0.75 * box["height"])
        mouse.down()
        mouse.move(x, box["y"] + 0.60 * box["height"])
        expect(self.levels).to_have_text(["58%", "50%"])
        expect(play).to_be_disabled()
        self.page.evaluate("""() => {
          Object.defineProperty(document, 'hidden', {configurable: true, value: true});
          document.dispatchEvent(new Event('visibilitychange'));
          delete document.hidden;
          document.dispatchEvent(new Event('visibilitychange'));
        }""")
        expect(play).to_be_enabled()
        mouse.move(x, box["y"] + 0.25 * box["height"])
        expect(pad.locator(".contact")).to_have_count(0)
        expect(self.levels).to_have_text(["58%", "50%"])
        mouse.up()
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        self.assertEqual(self.page.evaluate("calls.length"), 1)

    def test_simulated_rejects_wrong_strip_and_wrong_start_before_rendering(self):
        self.page.emulate_media(reduced_motion="reduce")
        play = self.open_simulated("window.good = trial;")
        for side, x, start in [
            ("Left", 0.94, 50),
            ("Left", 0.13, 50),
            ("Left", 0.06, 0),
            ("Right", 0.06, 50),
            ("Right", 0.94, 19),
        ]:
            with self.subTest(side=side, x=x, start=start):
                self.button(side + " edge").click()
                self.page.evaluate(
                    """([x, start]) => {
                    window.trial = () => ({x, levels: [start, ...Array(30).fill(99)]});
                }""",
                    [x, start],
                )
                play.click()
                expect(self.page.locator(".note")).to_contain_text("replay failed")
                expect(play).to_be_enabled()
                expect(self.levels).to_have_text(["50%", "50%"])
        self.page.evaluate("window.trial = good; undefined")
        play.click()
        expect(self.levels).to_have_text(["50%", "80%"])

    def test_simulated_bad_or_missing_replies_unlock_replay(self):
        play = self.open_simulated("""
        window.good = trial;
        window.trial = () => ({x: 0, levels: []});
        """)
        for trial in ["() => ({x: 0, levels: []})", "() => new Promise(() => {})"]:
            self.page.evaluate("window.trial = " + trial + "; undefined")
            play.click()
            expect(self.page.locator(".note")).to_contain_text("replay failed", timeout=8000)
            expect(play).to_be_enabled()
            expect(self.levels).to_have_text(["50%", "50%"])
        self.page.evaluate("window.trial = good; undefined")
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        expect(self.page.locator(".note.error")).to_have_count(0)

    def test_simulated_hide_during_motion_cancels_the_next_frame_and_releases_the_controls(self):
        play = self.open_simulated("""
        const request = window.requestAnimationFrame, cancel = window.cancelAnimationFrame;
        const frames = new Map();
        let id = 0;
        window.requestAnimationFrame = callback => { frames.set(++id, callback); return id };
        window.cancelAnimationFrame = handle => frames.delete(handle);
        window.tick = time => {
          const current = [...frames.values()];
          frames.clear();
          for (const callback of current) callback(time);
          return current.length;
        };
        window.pendingFrames = () => frames.size;
        window.restoreClock = () => {
          window.requestAnimationFrame = request;
          window.cancelAnimationFrame = cancel;
        };
        """)
        # Keep Playwright's own polling independent of the clock under test.
        self.page.evaluate("document.querySelector('header .key').click()")
        self.page.wait_for_function("pendingFrames() === 1", polling=10)
        self.assertEqual(self.page.evaluate("tick(0)"), 1)
        self.page.wait_for_function("document.querySelector('.contact') && pendingFrames() === 1", polling=10)
        self.page.evaluate("""() => {
          Object.defineProperty(document, 'hidden', {configurable: true, value: true});
          document.dispatchEvent(new Event('visibilitychange'));
          delete document.hidden;
        }""")
        self.page.wait_for_function("!document.querySelector('header .key').disabled", polling=10)
        self.assertEqual(self.page.evaluate("tick(240)"), 0)
        self.page.evaluate("restoreClock()")
        expect(play).to_be_enabled()
        expect(self.page.locator(".contact")).to_have_count(0)
        expect(self.levels).to_have_text(["50%", "50%"])
        play.click()
        expect(self.levels).to_have_text(["80%", "50%"])
        self.assertEqual(self.page.evaluate("calls.length"), 2)

    def in_preview(self, scale=1):
        self.page.close()
        self.page = self.browser.new_page(viewport={"width": 640, "height": 490}, device_scale_factor=scale)
        self.addCleanup(self.page.close)
        self.page.route("**/*", serve)
        self.page.add_init_script(BRIDGE + "\nstate.live = false;")
        self.page.goto(ORIGIN)
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")

    def boundary(self, side: str) -> Locator:
        return self.page.get_by_role("slider", name=side + " boundary")

    def test_extra_zones_stay_out_of_live_and_calibration(self):
        self.open_desktop()
        expect(self.button("Try zones")).to_have_count(0)
        self.button("Preview").click()
        self.button("Calibrate").click()
        expect(self.button("Try zones")).to_have_count(0)
        self.button("Cancel").click()
        expect(self.button("Try zones")).to_be_enabled()
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])

    def test_desktop_swipe_skips_form_reads_but_settings_and_calibration_stay_current(self):
        self.in_preview()
        self.button("Right edge").click()
        self.count_form_reads()
        self.page.evaluate("""() => {
          state.volume = 0;
          state.edge = 'right';
          state.touches = [{id: 0, x: 0.94, y: 0.7}];
        }""")
        expect(self.page.locator(".channel output")).to_have_text(["70%", "0%"])
        expect(self.page.locator(".contact")).to_have_count(1)
        self.assertEqual(self.page.evaluate("reads"), 0)
        self.page.evaluate("""() => {
          state.touches = [];
          state.edge = null;
          state.preview_epoch++;
          state.settings.right.width = 18;
          state.settings.left.action = 'off';
        }""")
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "18")
        expect(self.page.get_by_label("Left edge", exact=True)).to_have_value("off")
        expect(self.page.locator('.fader input[type="range"]').first).to_have_value("18")
        self.button("Calibrate").click()
        expect(self.button("Cancel")).to_be_visible()
        self.assertEqual(self.page.evaluate("state.calibration.side"), "right")

    def test_hidden_window_skips_snapshot_reads_then_resumes(self):
        self.page.add_init_script(
            BRIDGE
            + """
        window.concealed = true;
        window.reads = 0;
        window.hiddenTimers = 0;
        Object.defineProperties(document, {
          hidden: {get: () => concealed},
          visibilityState: {get: () => concealed ? 'hidden' : 'visible'}
        });
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = (cmd, args) => {
          if (cmd === 'snapshot' || cmd === 'poll_snapshot') reads++;
          return invoke(cmd, args);
        };
        const schedule = window.setTimeout;
        window.setTimeout = (fn, ms, ...args) => {
          if (concealed && (ms === 40 || ms === 500)) hiddenTimers++;
          return schedule(fn, ms, ...args);
        };
        const listen = document.addEventListener.bind(document);
        document.addEventListener = (type, ...args) => {
          if (type === 'visibilitychange') window.listening = true;
          return listen(type, ...args);
        };
        """
        )
        self.page.goto(ORIGIN)
        self.page.wait_for_function("window.listening || hiddenTimers")
        self.assertEqual(self.page.evaluate("[reads, hiddenTimers]"), [0, 0])
        self.page.evaluate("concealed = false; document.dispatchEvent(new Event('visibilitychange'))")
        expect(self.page.locator(".channel output")).to_have_text(["70%", "40%"])
        self.assertGreater(self.page.evaluate("reads"), 0)

    def test_resume_ignores_an_inflight_reply_from_before_hiding(self):
        self.page.add_init_script(
            BRIDGE
            + """
        window.concealed = false;
        Object.defineProperty(document, 'visibilityState', {get: () => concealed ? 'hidden' : 'visible'});
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
          const result = await invoke(cmd, args);
          if (cmd === 'poll_snapshot' && !window.finishOld) {
            return new Promise(resolve => { window.finishOld = () => resolve(result); });
          }
          return result;
        };
        """
        )
        self.page.goto(ORIGIN)
        self.page.wait_for_function("!!window.finishOld")
        self.page.evaluate("""() => {
          concealed = true;
          document.dispatchEvent(new Event('visibilitychange'));
          state.volume = 82;
          concealed = false;
          document.dispatchEvent(new Event('visibilitychange'));
        }""")
        levels = self.page.locator(".channel output")
        expect(levels).to_have_text(["70%", "82%"])
        self.page.evaluate("finishOld()")
        self.page.wait_for_function("polls.skipped > 0")
        expect(levels).to_have_text(["70%", "82%"])
        self.assertEqual(self.page.evaluate("polls.full"), 2)

    def test_idle_polls_skip_repeats_then_show_unknown_and_zero(self):
        self.open_desktop()
        self.page.wait_for_function("polls.skipped >= 3")
        self.assertEqual(self.page.evaluate("polls.full"), 1)
        self.page.evaluate("state.brightness = null")
        expect(self.levels.first).to_have_text("—")
        self.page.evaluate("state.brightness = 0")
        expect(self.levels.first).to_have_text("0%")
        self.assertEqual(self.page.evaluate("[polls.full, writes]"), [3, []])

    def test_lost_poll_reply_requires_a_full_retry(self):
        self.open_desktop()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          state.volume = 21;
          bridge.invoke = async (cmd, args) => {
            const reply = await invoke(cmd, args);
            if (cmd === 'poll_snapshot') {
              if (!window.dropped) {
                window.dropped = reply[0];
                throw Error('Reply lost');
              }
              window.retryKnown = args.known;
              bridge.invoke = invoke;
            }
            return reply;
          };
        }""")
        expect(self.levels.last).to_have_text("21%")
        expect(self.button("Preview")).to_be_enabled()
        self.assertEqual(self.page.evaluate("[retryKnown, polls.full, writes]"), [None, 3, []])

    def test_mode_receipt_invalidates_the_last_poll_even_if_the_tray_switches_back(self):
        self.open_desktop()
        self.page.wait_for_function("polls.skipped > 0")
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            const receipt = await invoke(cmd, args);
            if (cmd === 'set_live') {
              state.live = true;
              state.preview_epoch++;
            }
            if (cmd === 'poll_snapshot' && writes.length && !('afterMode' in window)) {
              window.afterMode = args.known;
            }
            return receipt;
          };
        }""")
        self.button("Preview").click()
        self.page.wait_for_function("polls.full >= 2")
        expect(self.button("Live")).to_have_attribute("aria-pressed", "true")
        self.assertTrue(self.page.evaluate("window.afterMode === null"))
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])

    def test_delayed_live_receipt_cannot_undo_a_polled_tray_pause(self):
        self.in_preview()
        self.check_late_receipt("set_live", "Live", "Preview")

    def test_delayed_save_receipt_keeps_newer_levels_from_the_same_epoch(self):
        self.open_desktop()
        self.boundary("Left").press("End")
        self.check_late_receipt("save_settings", "Apply changes", "Live")
        self.assertEqual(self.page.evaluate("state.settings.left.width"), 22)

    def check_late_receipt(self, command, button, expected_mode):
        self.page.evaluate(
            """command => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            // Freeze after one newer poll so no retry can hide a stale render.
            if (cmd === 'poll_snapshot' && window.sawNewer) return new Promise(() => {});
            const result = await invoke(cmd, args);
            if (cmd === command) {
              if (cmd === 'set_live') {
                state.live = false;
                state.preview_epoch++;
              }
              state.brightness = 31;
              return new Promise(resolve => { window.releaseReceipt = () => resolve(result); });
            }
            if (cmd === 'poll_snapshot' && window.releaseReceipt) window.sawNewer = true;
            return result;
          };
        }""",
            command,
        )
        self.button(button).click()
        level = self.page.locator(".channel.left output")
        expect(level).to_have_text("31%")
        self.page.evaluate("window.releaseReceipt()")
        expect(self.button("Live")).to_be_enabled()
        expect(self.button(expected_mode)).to_have_attribute("aria-pressed", "true")
        expect(level).to_have_text("31%")
        self.assertEqual(self.page.evaluate("writes.map(w => w[0])"), [command])

    def test_unchanged_poll_supersedes_an_older_preview_read(self):
        self.in_preview()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            if (cmd === 'poll_snapshot' && window.skippedAfterRead) return new Promise(() => {});
            const reply = await invoke(cmd, args);
            if (cmd === 'preview_settings') {
              return new Promise(resolve => { window.acceptDraft = () => resolve(reply); });
            }
            if (cmd === 'snapshot') {
              return new Promise(resolve => {
                window.releaseRead = () => resolve({...reply, brightness: 11});
              });
            }
            if (cmd === 'poll_snapshot' && reply === null && state.preview) {
              if (window.releaseRead) window.skippedAfterRead = true;
              else if (window.acceptDraft) window.acceptDraft();
            }
            return reply;
          };
        }""")
        self.boundary("Left").press("Home")
        self.page.wait_for_function("window.skippedAfterRead === true")
        self.page.evaluate("window.releaseRead()")
        expect(self.button("Apply changes")).to_be_enabled()
        expect(self.page.locator(".channel.left output")).to_have_text("70%")

    def test_zone_map_draws_native_bounds_and_preserves_the_unsaved_edge_draft(self):
        self.in_preview(1.5)
        self.boundary("Right").press("End")
        self.button("Try zones").click()
        expect(self.button("Live")).to_be_disabled()
        expect(self.button("Windows settings")).to_be_disabled()
        expect(self.button("Apply changes")).to_have_count(0)
        expect(self.button("Calibrate")).to_have_count(0)
        self.assertEqual(
            self.page.evaluate("state.zones.options"),
            {
                "top": "off",
                "bottom": "off",
                "lower_left": "off",
                "lower_right": "off",
                "corners": False,
            },
        )
        corners = self.page.get_by_role("switch", name="Corner play/pause and mute")
        expect(corners).to_be_disabled()
        expect(self.page.locator(".zone-overlap")).to_have_count(0)
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        self.page.locator(".zone.horizontal").click()
        expect(top).to_be_focused()
        top.select_option("volume")
        expect(corners).to_be_enabled()
        expect(self.page.locator(".zone-overlap")).to_have_count(1)
        self.assertEqual(
            self.page.locator(".zone-overlap").evaluate(
                "el => [el.style.left, el.style.top, el.style.width, el.style.height]"
            ),
            ["78%", "0%", "22%", "13%"],
        )
        expect(self.button("Top · Volume. Swipe right to increase. Edit top")).to_be_visible()
        self.page.get_by_role("combobox", name="Lower right", exact=True).select_option("brightness")
        corners.click()
        expect(self.button("Done")).to_be_enabled()
        self.assertEqual(
            self.page.evaluate("state.zones.options"),
            {
                "top": "volume",
                "bottom": "off",
                "lower_left": "off",
                "lower_right": "brightness",
                "corners": True,
            },
        )
        self.assertEqual(self.page.locator(".zone.horizontal").evaluate("el => el.style.height"), "13%")
        self.assertEqual(
            self.page.locator("button.zone.vertical").evaluate(
                "el => [el.style.left, el.style.top, el.style.width, el.style.height]"
            ),
            ["78%", "50%", "22%", "50%"],
        )
        self.page.evaluate("state.zones.active = 1")
        expect(self.page.locator(".zone.active")).to_have_count(1)
        expect(self.page.locator(".zone-readout")).to_contain_text("Lower right")
        expect(self.page.locator(".channel.engaged h2")).to_have_text("Brightness")
        self.page.evaluate("""() => {
          state.zones.active = null;
          state.zones.corner = {side:'right', end:'top', kind:'tap'};
          state.zones.media = {command:'play_pause', count:1};
        }""")
        expect(self.page.locator(".zone.active")).to_have_count(0)
        expect(self.page.locator(".zone-overlap.hit")).to_have_count(1)
        expect(self.page.locator(".zone-readout b")).to_have_text("Play / pause")
        expect(self.page.locator(".zone-readout span")).to_have_text("Top right · Tap")
        self.page.evaluate("state.zones.corner.kind = 'hold'; state.zones.media.command = 'mute'")
        expect(self.page.locator(".zone-readout b")).to_have_text("Toggle mute")
        expect(self.page.locator(".zone-readout span")).to_have_text("Top right · Hold")
        self.assertEqual(
            self.page.evaluate(
                "[document.documentElement.scrollWidth, document.documentElement.scrollHeight]"
            ),
            [640, 490],
        )
        self.button("Done").click()
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "22")
        self.assertEqual(
            self.page.evaluate("[state.zones, state.preview.right.width, writes]"), [None, 22, []]
        )
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        expect(top).to_have_value("off")
        self.page.keyboard.press("Escape")
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "22")
        self.button("Discard").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("[state.preview, writes]"), [None, []])

    def test_media_preview_displays_direction_and_count_without_writes(self):
        self.in_preview()
        self.button("Try zones").click()
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        bottom = self.page.get_by_role("combobox", name="Bottom", exact=True)
        lower = self.page.get_by_role("combobox", name="Lower right", exact=True)
        expect(lower.locator("option")).to_have_count(3)
        top.select_option("tracks")
        expect(self.button("Top · Tracks. Swipe left for previous, right for next. Edit top")).to_be_visible()
        for action in ["mute", "play_pause"]:
            bottom.select_option(action)
            expect(bottom).to_be_enabled()
            expect(bottom).to_have_value(action)
        for command, count, label in [("next", 2, "Next track"), ("previous", 1, "Previous track")]:
            self.page.evaluate("media => { state.zones.media = media }", {"command": command, "count": count})
            expect(self.page.locator(".zone-readout b")).to_have_text(label)
            expect(self.page.locator(".zone-readout span")).to_have_text(
                "2 steps" if count == 2 else "1 step"
            )
            expect(self.page.get_by_label("Volume preview", exact=True)).to_have_text("40%")
            expect(self.page.get_by_label("Brightness preview", exact=True)).to_have_text("70%")
        self.button("Done").click()
        expect(self.button("Try zones")).to_be_enabled()
        self.assertEqual(self.page.evaluate("[state.zones, state.muted, writes]"), [None, False, []])

    def test_shortcut_cancel_preview_apply_reopen_and_clear(self):
        self.in_preview()
        self.button("Try zones").click()
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        dialog = self.page.get_by_role("dialog", name="Top shortcut")
        key = dialog.get_by_role("combobox", name="Key", exact=True)
        preview = self.button("Preview shortcut")
        top.select_option("shortcut")
        expect(preview).to_be_disabled()
        dialog.get_by_role("combobox", name="Modifier").select_option("alt")
        key.select_option("115")
        expect(preview).to_be_disabled()
        expect(dialog).to_contain_text("Alt + F4 closes a window")
        self.button("Cancel").click()
        expect(top).to_have_value("off")
        top.select_option("shortcut")
        key.select_option("75")
        dialog.get_by_role("checkbox", name="Shift").check()
        expect(dialog.locator("output")).to_have_text("Ctrl + Shift + K")
        preview.click()
        expect(top).to_have_value("assigned")
        chord = {"shortcut": {"ctrl": True, "alt": False, "shift": True, "key": 75}}
        self.page.evaluate("command => { state.zones.media = { command, count: 1 } }", chord)
        expect(self.page.locator(".zone-readout b")).to_have_text("Ctrl + Shift + K")
        self.button("Keep zones").click()
        expect(self.button("Apply changes")).to_be_enabled()
        self.assertEqual(self.page.evaluate("state.preview.zones.top"), chord)
        self.assertEqual(self.page.evaluate("writes"), [])
        self.button("Apply changes").click()
        self.button("Try zones").click()
        expect(top).to_have_value("assigned")
        top.select_option("shortcut")
        expect(dialog.locator("output")).to_have_text("Ctrl + Shift + K")
        self.page.keyboard.press("Escape")
        expect(dialog).to_have_count(0)
        expect(top).to_have_value("assigned")
        top.select_option("shortcut")
        self.button("Clear").click()
        expect(top).to_have_value("off")
        self.button("Keep zones").click()
        self.button("Apply changes").click()
        expect(self.button("Apply changes")).to_have_count(0)
        self.assertEqual(self.page.evaluate("writes.map(([cmd]) => cmd)"), ["save_settings", "save_settings"])
        self.assertEqual(self.page.evaluate("state.settings.zones.top"), "off")
        self.assertFalse(self.page.evaluate("state.live"))

    def delay_zone_edits(self):
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          window.closeEpochs = [];
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'preview_zones') return invoke(cmd, args);
            if (args.options === null) {
              closeEpochs.push(args.epoch);
              return invoke(cmd, args);
            }
            return new Promise((resolve, reject) => {
              window.releaseEdit = () => resolve(invoke(cmd, args));
              window.rejectEdit = () => reject('Could not preview this binding.');
            });
          };
        }""")

    def test_zone_controls_keep_keyboard_focus_after_a_delayed_edit(self):
        self.in_preview()
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        self.delay_zone_edits()
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        corners = self.page.get_by_role("switch", name="Corner play/pause and mute")
        for field, key in [(top, "ArrowDown"), (corners, "Space")]:
            field.press(key)
            expect(field).to_be_disabled()
            self.page.evaluate("window.releaseEdit()")
            expect(field).to_be_enabled()
            expect(field).to_be_focused()

    def test_zone_edit_started_during_a_poll_keeps_focus(self):
        self.in_preview()
        self.button("Try zones").click()
        self.page.get_by_role("combobox", name="Top", exact=True).select_option("volume")
        corners = self.page.get_by_role("switch", name="Corner play/pause and mute")
        expect(corners).to_be_enabled()
        self.delay_zone_edits()
        # Start the edit after the poll updates the DOM, before passive effects run.
        corners.evaluate("""field => {
          const observer = new MutationObserver(() => {
            observer.disconnect();
            field.focus();
            field.click();
          });
          observer.observe(document.querySelector('.zone-readout span'),
                           {subtree: true, childList: true, characterData: true});
          state.feedback = 'Started outside the strip';
        }""")
        expect(corners).to_be_disabled()
        self.page.evaluate("window.releaseEdit()")
        expect(corners).to_be_enabled()
        expect(corners).to_be_focused()

    def test_escape_during_zone_edit_closes_once_with_the_updated_epoch(self):
        self.in_preview()
        self.boundary("Right").press("End")
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        self.delay_zone_edits()
        epoch = self.page.evaluate("state.preview_epoch")
        self.page.get_by_role("combobox", name="Top", exact=True).select_option("volume")
        expect(self.button("Done")).to_be_disabled()
        self.page.keyboard.press("Escape")
        self.page.keyboard.press("Escape")
        self.assertEqual(self.page.evaluate("closeEpochs"), [])
        self.page.evaluate("window.releaseEdit()")
        expect(self.button("Try zones")).to_be_enabled()
        self.assertEqual(
            self.page.evaluate("[closeEpochs, state.zones, state.preview.right.width, writes]"),
            [[epoch + 1], None, 22, []],
        )

    def test_deferred_escape_preserves_failed_media_edit_message(self):
        self.in_preview()
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        self.delay_zone_edits()
        self.page.get_by_role("combobox", name="Top", exact=True).select_option("tracks")
        expect(self.button("Done")).to_be_disabled()
        self.page.keyboard.press("Escape")
        self.page.evaluate("window.rejectEdit()")
        expect(self.button("Try zones")).to_be_enabled()
        expect(self.page.locator("footer .note")).to_contain_text("Could not preview this binding.")
        self.assertEqual(self.page.evaluate("[closeEpochs.length, state.zones, writes]"), [1, None, []])

    def test_click_away_during_media_edit_does_not_restore_field_focus(self):
        self.in_preview()
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        self.delay_zone_edits()
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        top.focus()
        top.select_option("tracks")
        expect(top).to_be_disabled()
        self.page.locator("h1").click()
        self.page.evaluate("window.releaseEdit()")
        expect(top).to_be_enabled()
        expect(top).not_to_be_focused()

    def test_forwarded_escape_from_open_zone_picker_leaves_guide_open(self):
        self.in_preview()
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        top = self.page.get_by_role("combobox", name="Top", exact=True)
        # Simulate a picker that forwards Escape to the webview before dismissing.
        top.evaluate("""field => {
          field.matches = selector => selector === ':open';
          field.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
          delete field.matches;
        }""")
        self.assertIsNotNone(self.page.evaluate("state.zones"))
        top.press("Escape")
        expect(self.button("Try zones")).to_be_enabled()

    def test_late_zone_update_cannot_reopen_the_guide_after_focus_loss(self):
        self.in_preview()
        self.button("Try zones").click()
        expect(self.button("Done")).to_be_enabled()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            const result = await invoke(cmd, args);
            if (cmd !== 'preview_zones') return result;
            state.zones = null;
            state.preview_epoch++;
            return new Promise(resolve => { window.releaseEdit = () => resolve(result); });
          };
        }""")
        self.page.get_by_role("combobox", name="Top", exact=True).select_option("brightness")
        expect(self.button("Try zones")).to_be_disabled()
        self.page.evaluate("""() => {
          window.reopened = false;
          new MutationObserver(records => {
            if (records.some(r => Array.from(r.addedNodes).some(n => n.matches?.('.zones'))))
              window.reopened = true;
          }).observe(document.querySelector('main'), {subtree:true, childList:true});
          window.releaseEdit();
        }""")
        expect(self.button("Try zones")).to_be_enabled()
        self.assertEqual(self.page.evaluate("[window.reopened, state.zones, writes]"), [False, None, []])

    def test_calibration_ack_after_focus_loss_cannot_reopen_the_guide(self):
        self.in_preview()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            const result = await invoke(cmd, args);
            if (cmd !== 'calibrate') return result;
            state.calibration = null;
            state.preview_epoch++;
            state.brightness = 41;
            return new Promise(resolve => { window.releaseStart = () => resolve(result); });
          };
        }""")
        self.button("Calibrate").click()
        self.page.wait_for_function("!!window.releaseStart")
        expect(self.page.locator(".channel.left output")).to_have_text("41%")
        self.page.evaluate("""() => {
          window.reopened = false;
          new MutationObserver(records => {
            if (records.some(r => Array.from(r.addedNodes).some(n => n.matches?.('.guide'))))
              window.reopened = true;
          }).observe(document.querySelector('main'), {subtree:true, childList:true});
          window.releaseStart();
        }""")
        expect(self.button("Calibrate")).to_be_enabled()
        self.assertEqual(
            self.page.evaluate("[window.reopened, state.calibration, writes]"), [False, None, []]
        )

    def test_calibration_retry_and_cancel_keep_the_prior_draft(self):
        self.in_preview()
        self.boundary("Right").press("End")
        self.button("Calibrate").click()
        expect(self.button("Live")).to_be_disabled()
        expect(self.button("Windows settings")).to_be_disabled()
        expect(self.button("Apply changes")).to_have_count(0)
        self.page.evaluate("""() => {
          state.calibration.samples = [{x: .88, y: .7, travel: .4, min_width: 10}];
          state.calibration.message = 'Second finger detected. Use one finger.';
        }""")
        expect(self.page.locator(".sample-start")).to_have_count(1)
        expect(self.page.locator(".guide")).to_contain_text("Second finger detected")
        expect(self.button("Try in Preview")).to_have_count(0)
        self.button("Start over").click()
        expect(self.page.locator(".sample-start")).to_have_count(0)
        self.assertEqual(self.page.evaluate("state.calibration.side"), "right")
        self.button("Cancel").click()
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "22")
        self.assertEqual(
            self.page.evaluate("[state.calibration, state.preview.right.width, writes]"), [None, 22, []]
        )

    def test_calibration_receipt_keeps_the_proposal_when_the_next_read_fails_or_stalls(self):
        for stall in (False, True):
            with self.subTest(stall=stall):
                self.in_preview()
                self.button("Calibrate").click()
                self.page.wait_for_function("!!state.calibration")
                self.page.evaluate(
                    """stall => {
                  state.calibration.samples = [.32, .36, .4].map(travel =>
                    ({x:.13, y:.7, travel, min_width:13}));
                  const bridge = window.__TAURI_INTERNALS__;
                  const invoke = bridge.invoke;
                  let closed = false;
                  bridge.invoke = async (cmd, args) => {
                    if (closed && !drafts.length && ['snapshot', 'poll_snapshot'].includes(cmd)) {
                      if (stall) return new Promise(() => {});
                      throw Error('Read after closing failed');
                    }
                    const result = await invoke(cmd, args);
                    if (cmd === 'calibrate' && args.side === null) closed = true;
                    return result;
                  };
                }""",
                    stall,
                )
                self.button("Try in Preview").click()
                expect(self.button("Skip right edge")).to_be_visible()
                self.page.wait_for_function("state.preview?.left.width === 13")
                self.assertEqual(
                    self.page.evaluate("[state.calibration, state.settings.left.width, writes]"),
                    [None, 12, []],
                )

    def test_delayed_try_receipt_cannot_replace_a_newer_session(self):
        self.in_preview()
        self.button("Calibrate").click()
        expect(self.button("Start over")).to_be_enabled()
        self.page.evaluate("""() => {
          state.calibration.samples = [.32, .36, .4].map(travel =>
            ({x:.13, y:.7, travel, min_width:13}));
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            const result = await invoke(cmd, args);
            if (cmd !== 'calibrate') return result;
            state.preview_epoch++;
            state.brightness = 41;
            return new Promise(resolve => { window.releaseTry = () => resolve(result); });
          };
        }""")
        self.button("Try in Preview").click()
        expect(self.page.locator(".channel.left output")).to_have_text("41%")
        self.page.evaluate("window.releaseTry()")
        expect(self.button("Calibrate")).to_be_enabled()
        expect(self.button("Skip right edge")).to_have_count(0)
        self.assertEqual(self.page.evaluate("[state.preview, drafts, writes]"), [None, [], []])

    def test_calibration_trials_skip_reset_and_explicit_apply(self):
        self.in_preview(1.5)
        self.button("Calibrate").click()
        self.page.evaluate("""state.calibration.samples = [
          {x:.06, y:.9, travel:.88, min_width:6}, {x:.12, y:.2, travel:.36, min_width:13},
          {x:.08, y:.7, travel:.32, min_width:6}
        ]""")
        expect(self.page.locator(".sample-start")).to_have_count(3)
        expect(self.page.locator(".guide")).to_contain_text("12% → 13%")
        expect(self.page.locator(".guide")).to_contain_text("12 points per swipe (closest speed)")
        points = self.page.get_by_role("spinbutton", name="Points per swipe")
        points.fill("0")
        expect(self.button("Try in Preview")).to_be_disabled()
        points.fill("30")
        self.button("Try in Preview").click()
        self.page.wait_for_function("state.preview?.left.sensitivity === 4")
        self.assertEqual(
            self.page.evaluate("[state.calibration, state.settings.left.width, writes]"), [None, 12, []]
        )
        self.page.evaluate("state.feedback = 'Started outside the strip'")
        expect(self.page.locator(".guide")).to_contain_text("Started outside the strip")
        self.page.evaluate("state.feedback = null")
        expect(self.page.locator(".guide")).to_contain_text("Swipe up and down")
        self.button("Calibrate right").click()
        expect(self.page.locator(".guide")).to_contain_text("Right edge")
        self.button("Cancel").click()
        self.button("Skip right edge").click()
        expect(self.boundary("Left")).to_have_attribute("aria-valuenow", "13")
        self.boundary("Right").press("End")
        self.button("Reset right edge tuning").click()
        self.button("Apply changes").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("writes.map(w => w[0])"), ["save_settings"])
        self.assertEqual(
            self.page.evaluate("[state.settings.left.width, state.settings.right.width, state.live]"),
            [13, 12, False],
        )

    def test_review_both_calibrated_edges_and_discard_without_writing(self):
        self.in_preview()
        self.button("Link from left").click()
        for start, x in [("Calibrate", 0.13), ("Calibrate right", 0.78)]:
            self.button(start).click()
            expect(self.page.locator(".sample-strip")).to_be_visible()
            self.page.evaluate(
                """x => {
              state.calibration.samples = [.31, .36, .4].map(travel => ({x, y:.7, travel, min_width:10}));
            }""",
                x,
            )
            self.button("Try in Preview").click()
        expect(self.page.locator(".comparison span")).to_have_text(
            [
                "Left 12% Normal → 13% Slowest",
                "Right 12% Normal → 22% Slowest",
            ]
        )
        expect(self.button("Apply changes")).to_be_enabled()
        self.assertFalse(self.page.evaluate("state.preview.linked"))
        self.button("Discard").click()
        expect(self.button("Live")).to_be_enabled()
        for side in ("Left", "Right"):
            expect(self.boundary(side)).to_have_attribute("aria-valuenow", "12")
        self.assertEqual(self.page.evaluate("[state.calibration, state.preview, writes]"), [None, None, []])

    def test_stalled_preview_times_out_and_retry_can_finish(self):
        self.in_preview()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'preview_settings') return invoke(cmd, args);
            bridge.invoke = invoke;
            return new Promise(() => {});
          };
        }""")
        self.boundary("Left").press("Home")
        expect(self.button("Retry")).to_be_enabled(timeout=9000)
        self.button("Retry").click()
        expect(self.button("Apply changes")).to_be_enabled()
        self.assertEqual(self.page.evaluate("[state.preview.left.width, writes]"), [6, []])

    def test_superseded_preview_failures_do_not_block_the_latest_draft(self):
        self.in_preview()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'preview_settings') return invoke(cmd, args);
            bridge.invoke = invoke;
            return new Promise((_, reject) => { window.rejectDraft = reject; });
          };
        }""")
        self.boundary("Left").press("Home")
        self.page.wait_for_function("!!window.rejectDraft")
        self.boundary("Right").press("End")
        self.page.evaluate("window.rejectDraft('old draft')")
        expect(self.button("Apply changes")).to_be_enabled()
        expect(self.button("Retry")).to_have_count(0)
        self.assertEqual(
            self.page.evaluate("[state.preview.left.width, state.preview.right.width, writes]"), [6, 22, []]
        )

    def test_late_preview_reply_does_not_restore_a_pre_pause_snapshot(self):
        for delayed in ("preview_settings", "snapshot"):
            with self.subTest(delayed=delayed):
                self.in_preview()
                self.check_delayed_pause(delayed)

    def check_delayed_pause(self, delayed):
        self.page.evaluate(
            """delayed => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = async (cmd, args) => {
            const result = await invoke(cmd, args);
            if (cmd === delayed && state.preview && !window.releaseAck) {
              state.preview = null;
              state.brightness = 41;
              return new Promise(resolve => { window.releaseAck = () => resolve(result); });
            }
            return result;
          };
        }""",
            delayed,
        )
        self.boundary("Left").press("Home")
        self.page.wait_for_function("!!window.releaseAck")
        expect(self.page.locator(".channel.left output")).to_have_text("41%")
        self.page.evaluate("""() => {
          window.staleLevel = false;
          const level = document.querySelector('.channel.left output');
          new MutationObserver(() => {
            if (level.textContent === '70%') window.staleLevel = true;
          }).observe(level, {subtree:true, childList:true, characterData:true});
          window.releaseAck();
        }""")
        self.page.wait_for_function("drafts.length === 2")
        expect(self.button("Apply changes")).to_be_enabled()
        self.assertEqual(
            self.page.evaluate("[window.staleLevel, state.preview.left.width, writes]"), [False, 6, []]
        )

    def test_independent_draft_discard_and_failed_apply(self):
        self.in_preview()
        self.boundary("Left").press("Home")
        self.page.wait_for_function("state.preview?.left.width === 6")
        self.assertEqual(
            self.page.evaluate("state.preview.right"), self.page.evaluate("state.settings.right")
        )
        self.assertEqual(self.page.evaluate("state.settings.left.width"), 12)
        expect(self.button("Live")).to_be_disabled()
        self.button("Discard").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertIsNone(self.page.evaluate("state.preview"))
        self.assertEqual(self.page.evaluate("writes"), [])
        self.boundary("Right").press("End")
        self.page.evaluate("window.failSave = true")
        self.button("Apply changes").click()
        expect(self.page.locator("footer .note")).to_contain_text("Could not save settings")
        self.assertEqual(self.page.evaluate("state.settings.right.width"), 12)
        self.assertEqual(self.page.evaluate("state.preview.right.width"), 22)
        self.page.evaluate("window.failSave = false")
        self.button("Apply changes").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("state.settings.right.width"), 22)
        self.assertEqual(self.page.evaluate("writes.map(w => w[0])"), ["save_settings", "save_settings"])
        self.assertIsNone(self.page.evaluate("state.preview"))

    def test_live_keeps_applied_rails_and_mappings_until_save(self):
        self.open_desktop()
        self.boundary("Left").press("End")
        self.button("Swap actions").click()
        expect(self.page.locator("footer .note")).to_contain_text("Live uses saved settings")
        expect(self.levels).to_have_text(["70%", "40%"])
        expect(self.page.locator(".channel.left select")).to_have_value("volume")
        self.assertEqual(self.page.evaluate("[writes, drafts]"), [[], []])
        self.button("Preview").click()
        self.page.wait_for_function("state.preview?.left.width === 22")
        expect(self.levels).to_have_text(["40%", "70%"])
        self.button("Apply changes").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("state.settings.left.action"), "volume")
        self.assertEqual(self.page.evaluate("state.settings.right.width"), 12)
        self.assertEqual(self.page.evaluate("writes.map(w => w[0])"), ["set_live", "save_settings"])

    def test_discard_wins_against_a_delayed_preview_and_newer_edits(self):
        self.in_preview()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'preview_settings' || window.finishDraft) return invoke(cmd, args);
            return new Promise(resolve => {
              window.finishDraft = () => resolve(invoke(cmd, args));
            });
          };
        }""")
        self.boundary("Left").press("Home")
        self.page.wait_for_function("!!window.finishDraft")
        self.boundary("Right").press("End")
        expect(self.button("Apply changes")).to_be_disabled()
        self.button("Discard").click()
        expect(self.button("Live")).to_be_disabled()
        self.page.evaluate("window.finishDraft()")
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("drafts.map(d => d?.left.width ?? null)"), [6, None])
        self.assertEqual(self.page.evaluate("[state.preview, writes]"), [None, []])

    def test_failed_preview_can_retry_without_saving(self):
        self.in_preview()
        self.page.evaluate("window.failPreview = true")
        self.boundary("Left").press("End")
        expect(self.button("Retry")).to_be_enabled()
        expect(self.button("Apply changes")).to_be_disabled()
        expect(self.boundary("Left")).to_have_attribute("aria-valuenow", "22")
        self.assertIsNone(self.page.evaluate("state.preview"))
        self.page.evaluate("window.failPreview = false")
        self.button("Retry").click()
        expect(self.button("Apply changes")).to_be_enabled()
        self.assertEqual(self.page.evaluate("state.preview.left.width"), 22)
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_retry_preview_inside_preferences_preserves_draft_until_apply(self):
        self.in_preview()
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        apply = dialog.get_by_role("button", name="Apply changes")
        retry = dialog.get_by_role("button", name="Retry", exact=True)
        self.page.evaluate("window.failPreview = true")
        dialog.get_by_role("slider", name="Pause after typing").press("End")
        expect(dialog.locator("[role=alert]")).to_contain_text("Retry")
        expect(apply).to_be_disabled()
        expect(retry).to_be_enabled()
        # Hold the retry response to verify that clicking Retry alone cannot enable Apply.
        self.page.evaluate("""() => {
          window.failPreview = false;
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'preview_settings') return invoke(cmd, args);
            return new Promise(resolve => {
              window.finishRetry = () => resolve(invoke(cmd, args));
            });
          };
        }""")
        retry.click()
        self.page.wait_for_function("!!window.finishRetry")
        expect(apply).to_be_disabled()
        self.page.evaluate("window.finishRetry()")
        expect(dialog).to_be_visible()
        expect(apply).to_be_enabled()
        expect(retry).to_have_count(0)
        expect(dialog.locator("[role=alert]")).to_have_count(0)
        self.assertEqual(self.page.evaluate("drafts.map(d => d.typing_ms)"), [1500, 1500])
        self.assertEqual(self.page.evaluate("[state.settings.typing_ms, writes]"), [0, []])
        apply.click()
        expect(dialog).not_to_be_visible()
        self.assertEqual(self.page.evaluate("writes.map(w => w[0])"), ["save_settings"])
        self.assertEqual(self.page.evaluate("state.settings.typing_ms"), 1500)

    def test_keyboard_link_and_apply_at_minimum_size_and_high_dpi(self):
        for scale in [1, 1.5]:
            with self.subTest(scale=scale):
                self.in_preview(scale)

                # Navigate from the start without pointing at a control.
                def tab_to(target):
                    for _ in range(28):
                        if target.evaluate("el => el === document.activeElement"):
                            return
                        self.page.keyboard.press("Tab")
                    self.fail("Could not reach " + str(target))

                tab_to(self.boundary("Right"))
                self.page.keyboard.press("ArrowLeft")
                expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "13")
                tab_to(self.button("Link from right"))
                self.page.keyboard.press("Space")
                expect(self.boundary("Left")).to_have_attribute("aria-valuenow", "13")
                tab_to(self.page.get_by_role("slider", name="right sensitivity"))
                self.page.keyboard.press("End")
                self.page.keyboard.press("Tab")
                self.page.keyboard.press("Space")
                expect(self.button("Apply changes")).to_be_enabled()
                tab_to(self.button("Apply changes"))
                self.page.keyboard.press("Enter")
                expect(self.button("Live")).to_be_enabled()
                for side in ["left", "right"]:
                    value = self.page.evaluate("s => state.settings[s]", side)
                    self.assertEqual((value["width"], value["sensitivity"], value["reverse"]), (13, 5, True))
                self.assertEqual(self.page.evaluate("writes.length"), 1)
                self.assertEqual(
                    self.page.evaluate(
                        "[document.documentElement.scrollWidth, document.documentElement.scrollHeight]"
                    ),
                    [640, 490],
                )

    def test_drag_both_boundaries_and_cancel_with_escape(self):
        self.in_preview()
        pad = self.page.locator(".pad").bounding_box()
        if pad is None:
            self.fail("Touchpad is hidden before the boundary drag")
        mouse = self.page.mouse
        for side, target in [("Left", 6), ("Right", 22)]:
            handle = self.boundary(side)
            start = handle.bounding_box()
            if start is None:
                self.fail(f"{side} boundary is hidden")
            pos = target if side == "Left" else 100 - target
            x = pad["x"] + pad["width"] * pos / 100
            y = pad["y"] + pad["height"] / 2
            mouse.move(start["x"] + start["width"] / 2, y)
            mouse.down()
            mouse.move(x, y)
            mouse.up()
            expect(handle).to_have_attribute("aria-valuenow", str(target))
            rail = self.page.locator(".rail." + side.lower()).bounding_box()
            if rail is None:
                self.fail(f"{side} rail is hidden after the drag")
            self.assertAlmostEqual(rail["width"] / pad["width"], target / 100, delta=0.001)
        expect(self.button("Apply changes")).to_be_enabled()
        mouse.down()
        mouse.move(x + pad["width"] * 0.1, y)
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "12")
        self.page.keyboard.press("Escape")
        mouse.up()
        expect(self.boundary("Right")).to_have_attribute("aria-valuenow", "22")
        self.page.wait_for_function("state.preview?.right.width === 22")
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_settings_keyboard_navigation_and_escape_in_forced_colors(self):
        self.page.emulate_media(forced_colors="active", reduced_motion="reduce")
        self.open_desktop()
        expect(self.page.locator(".wave")).to_have_css("transition-duration", "0s")
        opener = self.button("Windows settings")
        opener.press("Enter")
        dialog = self.page.get_by_role("dialog", name="Windows settings")
        expect(dialog).to_be_visible()
        expect(self.button("Close settings")).to_be_focused()
        self.page.keyboard.press("Tab")
        indicator = dialog.get_by_role("switch", name="Show level on screen")
        expect(indicator).to_be_focused()
        expect(indicator).to_have_css("appearance", "auto")
        self.page.keyboard.press("Space")
        expect(indicator).not_to_be_checked()
        expect(dialog.get_by_role("switch", name="Hold pointer during swipes")).to_be_disabled()
        self.page.keyboard.press("Tab")
        pause = dialog.get_by_role("slider", name="Pause after typing")
        expect(pause).to_be_focused()
        for key, value in [("ArrowRight", "50 milliseconds"), ("End", "1500 milliseconds"), ("Home", "Off")]:
            self.page.keyboard.press(key)
            expect(pause).to_have_attribute("aria-valuetext", value)
        self.page.keyboard.press("Escape")
        expect(dialog).not_to_be_visible()
        expect(opener).to_be_focused()
        opener.press("Enter")
        expect(indicator).to_be_checked()
        expect(dialog.get_by_role("button", name="Apply changes")).to_be_disabled()
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_live_announces_readiness_without_speaking_every_level(self):
        self.open_desktop()
        status = self.page.locator(".channel.left .level-status")
        expect(status).to_have_attribute("aria-live", "polite")
        expect(self.levels.first).to_have_attribute("aria-live", "off")
        for level, reading, message in [
            (None, True, "Checking brightness."),
            (None, False, "Brightness reading unavailable."),
            (0, False, "Brightness reading ready."),
            (73, True, "Brightness reading ready."),
        ]:
            self.page.evaluate(
                "sample => Object.assign(state, sample)", {"brightness": level, "reading": reading}
            )
            expect(self.levels.first).to_have_text(
                f"{level}%" if level is not None else "…" if reading else "—"
            )
            expect(status).to_have_text(message)
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_levels_and_contacts_recover_without_sending_commands(self):
        self.open_desktop()
        self.page.evaluate("Object.assign(state, {reading:true, brightness:null, muted:true})")
        expect(self.levels).to_have_text(["…", "40%"])
        expect(self.page.locator(".channel.right h2")).to_contain_text("Muted")
        expect(self.page.locator(".channel.left [aria-live=polite]")).to_have_text("Checking brightness.")
        self.page.evaluate("state.reading = false")
        expect(self.levels).to_have_text(["—", "40%"])
        expect(self.page.locator(".rail.left .lit")).to_have_count(0)
        self.page.evaluate("""Object.assign(state, {brightness:0, volume:100,
          touches:[{id:1,x:0.01,y:0.4},{id:2,x:0.8,y:0.8}]})""")
        expect(self.levels).to_have_text(["0%", "100%"])
        expect(self.page.locator(".contact")).to_have_count(2)
        expect(self.page.locator(".coords")).to_have_text("Lift all fingers")
        expect(self.page.locator(".scan")).to_have_count(0)
        self.page.evaluate("Object.assign(state, {brightness:71, touches:[], muted:false})")
        expect(self.levels).to_have_text(["71%", "100%"])
        expect(self.page.locator(".contact")).to_have_count(0)
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_late_live_snapshot_cannot_undo_a_pause(self):
        self.check_pause_with_delayed_snapshot(fails=False)

    def test_late_live_error_cannot_disconnect_a_successful_pause(self):
        self.check_pause_with_delayed_snapshot(fails=True)

    def check_pause_with_delayed_snapshot(self, fails):
        self.open_desktop()
        # Hold one in-flight Live read across the pause. Block the next poll
        # so a stale render cannot be hidden by a subsequent good snapshot.
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd !== 'poll_snapshot') return invoke(cmd, args);
            const before = [polls.revision, structuredClone(state)];
            return new Promise((resolve, reject) => {
              if (!window.releaseLive) window.releaseLive = fails =>
                fails ? reject(Error('Old snapshot failed')) : resolve(before);
              else window.nextPoll = true;
            });
          };
        }""")
        self.page.wait_for_function("!!window.releaseLive")
        self.button("Preview").click()
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        self.page.evaluate("fails => window.releaseLive(fails)", fails)
        self.page.wait_for_function("window.nextPoll === true")
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])

    def start_pause_with_overlapping_read(self):
        self.open_desktop()
        self.page.evaluate("""() => {
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => {
            if (cmd === 'set_live') {
              return new Promise((resolve, reject) => {
                window.finishPause = async fail => {
                  const paused = await invoke(cmd, args);
                  if (fail) reject('Could not save startup mode');
                  else resolve(paused);
                };
              });
            }
            if (cmd !== 'poll_snapshot' || !window.finishPause) return invoke(cmd, args);
            if (!window.finishRead) {
              const live = [polls.revision, {...structuredClone(state), brightness: 32}];
              return new Promise((resolve, reject) => {
                window.finishRead = fail => fail ? reject(Error('Read failed')) : resolve(live);
              });
            }
            // Only a read explicitly restarted after a failed pause can recover the view.
            if (window.allowRefresh) return invoke(cmd, args);
            return new Promise(() => {});
          };
        }""")
        self.button("Preview").click()
        self.page.wait_for_function("!!window.finishRead")

    def test_poll_before_mode_change_does_not_hide_the_newer_receipt(self):
        self.start_pause_with_overlapping_read()
        self.page.evaluate("window.finishRead(false)")
        expect(self.levels.first).to_have_text("32%")
        self.page.evaluate("window.finishPause(false)")
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        expect(self.levels.first).to_have_text("70%")

    def test_pause_failure_refreshes_before_the_old_live_read_returns(self):
        self.start_pause_with_overlapping_read()
        self.page.evaluate("window.allowRefresh = true; window.finishPause(true)")
        expect(self.page.locator("footer .note")).to_contain_text("Could not save startup mode")
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        self.page.evaluate("window.allowRefresh = false; window.finishRead(false)")
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])

    def test_successful_pause_clears_a_read_error_during_the_command(self):
        self.start_pause_with_overlapping_read()
        self.page.evaluate("window.finishRead(true)")
        expect(self.page.locator("footer .note")).to_contain_text("Cannot reach")
        self.page.evaluate("window.finishPause(false)")
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])

    def test_cursor_hold_preview_shows_native_feedback_and_escape_discards_the_draft(self):
        self.in_preview()
        self.page.emulate_media(forced_colors="active")
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        dialog.get_by_role("switch", name="Hold pointer during swipes").check()
        travel = dialog.get_by_role("slider", name="Left hold travel")
        expect(travel).to_have_css("appearance", "auto")
        expect(travel).to_have_value("4")
        travel.press("Home")
        expect(travel).to_have_attribute("aria-valuetext", "On touch")
        dialog.get_by_role("slider", name="Left hold delay").press("ArrowRight")
        dialog.get_by_role("switch", name="Hold on right edge").uncheck()
        expect(dialog.get_by_role("slider", name="Right hold travel")).to_be_disabled()
        expect(dialog.get_by_role("slider", name="Right hold delay")).to_be_disabled()
        self.page.wait_for_function("state.preview?.cursor?.right.enabled === false")
        self.assertEqual(
            self.page.evaluate("state.preview.cursor.left"), {"enabled": True, "travel": 0, "delay_ms": 25}
        )
        self.assertTrue(dialog.evaluate("el => el.scrollWidth <= el.clientWidth"))
        self.page.evaluate("state.hold_ready = true; state.touches = [{id:1,x:0.02,y:0.6}]")
        status = dialog.get_by_role("region", name="Pointer hold settings").get_by_role("status")
        expect(status).to_have_text("Would hold pointer")
        expect(self.page.locator(".coords")).to_have_text("Would hold pointer")
        self.page.evaluate("state.hold_ready = false; state.touches = []")
        expect(status).to_have_text("Pointer free")
        self.page.keyboard.press("Escape")
        expect(dialog).not_to_be_visible()
        self.page.wait_for_function("state.preview === null")
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_disconnect_clears_both_hold_indicators_and_reconnect_reads_the_release(self):
        self.open_desktop()
        self.page.evaluate("""state.settings.hold = true; state.hold_available = true;
            state.hold_ready = true; state.touches = [{id:3,x:0.02,y:0.6}]""")
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        status = dialog.get_by_role("region", name="Pointer hold settings").get_by_role("status")
        pad = self.page.locator(".coords")
        expect(status).to_have_text("Pointer held")
        expect(pad).to_have_text("Pointer held")
        # An unapplied Live edit must not replace the operating system's current state.
        dialog.get_by_role("switch", name="Hold on left edge").uncheck()
        expect(status).to_have_text("Pointer held")
        self.page.evaluate("window.offline = true; state.hold_ready = false; state.touches = []")
        expect(dialog.get_by_role("alert")).to_contain_text("Cannot reach")
        expect(status).to_have_text("Hold status unavailable")
        expect(pad).to_have_count(0)
        self.page.evaluate("window.offline = false")
        expect(status).to_have_text("Live uses saved settings")
        expect(pad).to_have_count(0)
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_failed_and_pending_preview_hide_previous_hold_until_retry_acknowledged(self):
        self.in_preview()
        self.page.evaluate("""state.settings.hold = true; state.hold_available = true;
            state.hold_ready = true; state.touches = [{id:3,x:0.02,y:0.6}]; window.failPreview = true""")
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        status = dialog.get_by_role("region", name="Pointer hold settings").get_by_role("status")
        pad = self.page.locator(".coords")
        expect(status).to_have_text("Would hold pointer")
        expect(pad).to_have_text("Would hold pointer")
        dialog.get_by_role("switch", name="Hold on left edge").uncheck()
        expect(dialog.get_by_role("alert")).to_contain_text("Retry")
        expect(status).to_have_text("Preview unavailable")
        expect(pad).not_to_have_text("Would hold pointer")
        self.page.evaluate("""() => {
          window.failPreview = false;
          const bridge = window.__TAURI_INTERNALS__;
          const invoke = bridge.invoke;
          bridge.invoke = (cmd, args) => cmd === 'preview_settings'
            ? new Promise(resolve => { window.ackHold = () => {
                state.hold_ready = false;
                state.touches = [];
                resolve(invoke(cmd, args));
              }; })
            : invoke(cmd, args);
        }""")
        dialog.get_by_role("button", name="Retry").click()
        self.page.wait_for_function("!!window.ackHold")
        expect(status).to_have_text("Updating Preview…")
        expect(pad).not_to_have_text("Would hold pointer")
        self.page.evaluate("window.ackHold()")
        expect(status).to_have_text("Pointer free")
        expect(pad).to_have_count(0)
        self.assertFalse(self.page.evaluate("state.preview.cursor.left.enabled"))
        self.page.evaluate("state.hold_ready = true; state.touches = [{id:4,x:0.98,y:0.6}]")
        expect(status).to_have_text("Would hold pointer")
        expect(pad).to_have_text("Would hold pointer")
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_cursor_hold_live_persists_independent_rules_and_can_turn_off_when_unavailable(self):
        self.open_desktop()
        self.page.evaluate("""state.hold_available = true;
            state.settings.zones = {top:'mute', bottom:'off', lower_left:'off', lower_right:'off', corners:false}""")
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        master = dialog.get_by_role("switch", name="Hold pointer during swipes")
        master.check()
        dialog.get_by_role("switch", name="Hold on left edge").uncheck()
        dialog.get_by_role("slider", name="Right hold travel").press("End")
        dialog.get_by_role("slider", name="Right hold delay").press("End")
        dialog.get_by_role("switch", name="Hold on top and bottom swipes").uncheck()
        self.assertEqual(self.page.evaluate("[drafts, writes]"), [[], []])
        apply = dialog.get_by_role("button", name="Apply changes")
        apply.click()
        expect(dialog).not_to_be_visible()
        rules = {
            "left": {"enabled": False, "travel": 4, "delay_ms": 0},
            "right": {"enabled": True, "travel": 20, "delay_ms": 500},
            "horizontal": False,
        }
        self.assertEqual(self.page.evaluate("state.settings.cursor"), rules)
        self.page.evaluate("state.hold_ready = true; state.touches = [{id:1,x:0.98,y:0.25}]")
        expect(self.page.locator(".coords")).to_have_text("Pointer held")
        self.page.evaluate("state.hold_ready = false; state.hold_available = false; state.touches = []")
        self.button("Windows settings").click()
        expect(dialog.get_by_role("slider", name="Right hold delay")).to_have_value("500")
        master.uncheck()
        expect(dialog.get_by_role("slider", name="Right hold delay")).to_have_count(0)
        apply.click()
        expect(dialog).not_to_be_visible()
        self.assertFalse(self.page.evaluate("state.settings.hold"))
        self.assertEqual(self.page.evaluate("state.settings.cursor"), rules)
        self.assertEqual(self.page.evaluate("writes.map(([cmd]) => cmd)"), ["save_settings"] * 2)

    def test_reset_hold_rules_matches_legacy_settings_without_saving(self):
        self.open_desktop()
        self.page.evaluate("state.settings.hold = true; state.hold_available = true")
        self.button("Windows settings").click()
        dialog = self.page.locator("dialog.preferences")
        reset = dialog.get_by_role("button", name="Reset hold settings")
        expect(reset).to_be_disabled()
        dialog.get_by_role("slider", name="Left hold travel").press("End")
        reset.click()
        expect(dialog.get_by_role("slider", name="Left hold travel")).to_have_value("4")
        expect(dialog.get_by_role("button", name="Apply changes")).to_be_disabled()
        self.assertEqual(self.page.evaluate("writes"), [])

    def test_failed_save_preserves_draft_and_retry_applies_once(self):
        self.open_desktop()
        self.button("Windows settings").click()
        hold = self.page.get_by_role("switch", name="Hold pointer during swipes")
        expect(hold).to_be_disabled()
        self.page.evaluate("state.hold_available = true")
        hold.check()
        self.page.get_by_role("slider", name="Pause after typing").press("End")
        apply = self.page.locator("dialog.preferences").get_by_role("button", name="Apply changes")
        self.page.evaluate("window.failSave = true")
        apply.click()
        expect(self.page.locator("dialog [role=alert]")).to_have_text("Could not save settings")
        expect(self.page.locator("dialog [role=alert]")).to_be_in_viewport()
        expect(hold).to_be_checked()
        self.assertFalse(self.page.evaluate("state.settings.hold"))
        self.page.evaluate("window.failSave = false")
        apply.click()
        expect(self.page.locator("dialog.preferences")).not_to_be_visible()
        writes = self.page.evaluate("writes")
        self.assertEqual([cmd for cmd, _ in writes], ["save_settings", "save_settings"])
        self.assertEqual(writes[0], writes[1])
        self.assertEqual(writes[1][1]["settings"]["typing_ms"], 1500)
        self.assertTrue(writes[1][1]["settings"]["hold"])
        self.assertFalse(writes[1][1]["recover"])

    def test_pause_disconnect_and_explicit_settings_recovery(self):
        self.open_desktop()
        self.button("Preview").click()
        expect(self.button("Preview")).to_have_attribute("aria-pressed", "true")
        self.page.evaluate("window.offline = true")
        expect(self.button("Live")).to_be_disabled()
        expect(self.page.locator("footer .note")).to_contain_text("Cannot reach")
        self.page.evaluate("state.recovery = true; window.offline = false")
        expect(self.button("Recover settings")).to_be_enabled()
        expect(self.button("Live")).to_be_disabled()
        self.button("Recover settings").click()
        self.button("Cancel").click()
        self.assertEqual(self.page.evaluate("writes"), [["set_live", {"live": False}]])
        self.button("Recover settings").click()
        self.button("Back up and replace").click()
        expect(self.button("Live")).to_be_enabled()
        self.assertEqual(self.page.evaluate("writes.map(([cmd]) => cmd)"), ["set_live", "save_settings"])
        self.assertTrue(self.page.evaluate("writes[1][1].recover"))
        self.assertFalse(self.page.evaluate("state.live"))

    def test_browser_preview_center_crossing_and_lift(self):
        self.page.goto(ORIGIN)
        pad = self.page.locator(".pad.demo")
        box = pad.bounding_box()
        if box is None:
            self.fail("Touchpad is hidden before the simulated swipe")
        levels = self.page.locator(".channel output")
        for start, expected in [(0.5, "50%"), (0.02, "80%")]:
            x = box["x"] + box["width"] * 0.02
            self.page.mouse.move(box["x"] + box["width"] * start, box["y"] + box["height"] * 0.75)
            self.page.mouse.down()
            self.page.mouse.move(x, box["y"] + box["height"] * 0.25)
            self.page.mouse.up()
            expect(levels).to_have_text([expected, "50%"])
            expect(self.page.locator(".contact")).to_have_count(0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
