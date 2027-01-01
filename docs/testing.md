# Testing Gliscor

Choose a check that exercises the behavior you changed. A passing browser simulation says nothing about whether a given panel accepts a brightness change.

## Automated checks

Run commands from the repository root after [setting up the project](development.md).

| Command | What it checks |
| --- | --- |
| `npm run typecheck` | Strict TypeScript and unused names in the app and the IPC benchmark |
| `npm run lint` | ESLint, React hooks, Stylelint, Markdownlint and Knip |
| `npm run format:check` | Prettier for TypeScript, TSX, CSS and JavaScript |
| `npm run check` | Type checking, lint, formatting, Node tests and IPC replay tests |
| `npm test` | Node tests for the browser model, settings and shared swipe fixtures |
| `npm run test:coverage` | The same suite with coverage for loaded `.ts` files under `frontend/`. CI requires 95% of lines and 90% of branches. A report with no measured lines fails. |
| `npm run build` | TypeScript and the production frontend bundle |
| `python -B .github/check_versions.py` | Package names and versions across manifests and lockfiles, using Python 3.11 or newer |
| `python -B -m unittest discover -s .github -v` | PR job selection, labels, Windows package verification and Linux process checks using a simulated process tree |
| `cargo test --manifest-path native/Cargo.toml --release --locked` | Slint editing, settings compatibility and Windows runtime tests. See [the visual checks](../native/README.md#build-and-check) for the two window sizes. |
| `python -B tests-web/desktop_ui.py` | Desktop interactions with simulated Tauri replies in headless Edge. Requires a current `dist/`, Python Playwright and Microsoft Edge. |
| `python -B tests-web/test_visuals.py` | Screenshot checks with a clipped label in Edge and damaged copies of the Slint references. Requires the same setup plus Pillow. |
| `git diff --check` | Whitespace errors in unstaged changes |

The [quality workflow](../.github/workflows/quality.yml) uses a [separate lockfile](../tools/quality/package-lock.json) for lint tools. A normal build only needs the root dependencies. To run the lint and formatting commands on a development machine, prepare the tools once with `npm --prefix tools/quality ci --ignore-scripts`. Use `npm run format` to apply Prettier.

The app and the benchmark use the root TypeScript compiler. The ESLint parser has its own compatible TypeScript dependency. Both compilers stay out of the shipped executable.

For the packaging scripts, benchmark reports and desktop tests, run the following with the Python dependencies from the quality workflow.

```sh
ruff check .github tests-web benchmarks/ipc
ruff format --check .github tests-web benchmarks/ipc
mypy .github tests-web benchmarks/ipc
typos --hidden --exclude .git
```

CI also checks Rust formatting, including the standalone benchmark modules. On a formatting mismatch, the failed job provides a `rustfmt-patch` artifact. Inspect its diff before applying it. The workflow never pushes changes. The Nix job runs `nixfmt` and `statix check` when the checkout contains Nix files. It prints any formatting diff and fails if the formatter changed a tracked Nix file.

After generating the icon and building the frontend, these are the Windows runner’s native checks.

```powershell
cargo fmt --manifest-path crates/gliscor-core/Cargo.toml --check
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path src-tauri/Cargo.toml --release --locked --all-targets --features tauri/custom-protocol -- -D deprecated -D clippy::correctness -D clippy::suspicious -D clippy::perf
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features tauri/custom-protocol
```

The [reader integration test](../src-tauri/tests/level_reader.rs) launches the executable in helper mode and checks a reply before any panel subscription exists. The [desktop suite](../tests-web/desktop_ui.py) intercepts the native bridge. Neither proves physical touchpad input.

## Replay without a touchpad

The Ubuntu checks job runs `cargo test --manifest-path crates/gliscor-core/Cargo.toml --locked --all-targets`.
The [Linux workflow](../.github/workflows/linux.yml) also builds the desktop feature
and checks the [packaged app in WebKitGTK](linux.md#verification).
The [macOS workflow](../.github/workflows/macos.yml) checks the app bundle
and runs [two WKWebView sessions](macos.md#automated-checks) on Apple Silicon.
The [replay tests](../crates/gliscor-core/src/replay/tests.rs) feed the same swipe fixtures
to both edges and check starts in the center, interrupted contacts and report
gaps around 250 ms. They also check that saved desktop preferences cannot
activate Live during replay. The Windows job runs the library tests alongside
the desktop tests.

Use one clock for all pads in a replay. A split report (`None`) interrupts the
swipe. Only a complete, unblocked empty frame from the same pad counts as a lift.

An idle report from another pad leaves a fresh swipe and any queued adjustment
intact. It does not restart the 250 ms timeout. If pad A last reported a contact
at 80 ms, send empty reports from pad B at 329 ms and 330 ms. The contact should
still be visible at 329 ms and disappear at 330 ms.

Now touch both pads and lift one finger. Keep moving the remaining finger in
the trace. The meter must stay put until both pads report a clean lift and a
new swipe starts. Repeat in reverse lift order with the second finger starting
in the center and moving to an edge.

For a corner hold, compare a timer tick at 500 ms with the last contact at
250 ms and at 251 ms. Only the second case has a fresh contact.

## Reproduce a failing case

The [model tests](../tests-web/properties.test.mjs) use fixed seeds. Run `node --test tests-web/properties.test.mjs` to replay the same swipe paths and calibration samples. A swipe failure includes the trial and segment. Keep the turning points when reducing a failure to a short trace.

Calibration samples use a simulated 1024-unit pad. Each stroke starts within 22% of the edge, travels at least 10% vertically and moves at most 3.5% sideways. Its minimum width comes from the deepest point reached, including the recognizer’s 2.5% motion allowance.

The Rust suite tries every truncation point in two saved settings formats and checks shortcut keys against all eight modifier combinations. It also replays a shortcut across two simulated touchpads that reuse a contact ID. These tests never send keystrokes.

For keyboard regressions, the Edge tests emulate forced colors and reduced motion. They check Tab order, Escape, focus return, slider values and the text exposed to assistive technology. Test speech output separately with a screen reader.

## CI and security checks

- [Pull request checks](../.github/workflows/pr.yml) compares the proposed merge with its first parent. The **Select checks** summary lists what will run. Unrelated jobs appear as **Skipped**. Renames count as a deletion and an addition. Changes to the [selection rules](../.github/pr_checks.py) and unfamiliar paths run the full suite. The Nix job needs a tracked Nix file.
- Ordinary Markdown edits run Markdown lint and spelling. Changes to `docs/portable.md` also require the Windows package check.
- Shared Rust code, frontend assets, app lockfiles and license files trigger all three desktop builds. Changes to the simulated Preview backend run the Linux and macOS jobs. Platform-specific code runs its own checks. A change to `default.nix` alone runs the Nix checks and spelling.
- The [Windows workflow](../.github/workflows/windows.yml) checks the frontend, builds the app, runs Clippy and the native and Edge suites, then [checks the portable folder](releasing.md#verify-the-package). Pull requests can reuse compiled dependencies from `main`. Only pushes to `main` save the Rust build cache.
- The [dependency audits](../.github/workflows/dependencies.yml) run on manifest, lockfile and audit workflow changes, and weekly. The Rust job caches the pinned `cargo-audit` executable. Each run checks the lockfile against the advisory database.
- When a pull request triggers any [CodeQL scan](../.github/workflows/codeql.yml), all four run so GitHub can compare the results with `main`. The scans cover GitHub Actions, JavaScript and TypeScript, Python and Rust. Workflow lint and other jobs still follow their own file rules. Weekly and manual runs scan all four. Pushes to `main` scan all four unless the changes are confined to Markdown and `docs/`.

### Automatic pull request labels

The [label workflow](../.github/workflows/labels.yml) updates `docs`, `frontend`, `backend`, `rust`, `dependencies` and `ci` when a PR opens or its commits change. A PR can have several of these labels. The workflow creates missing labels as needed and leaves unrelated labels alone.

`skip:ci` means only Markdown or documentation images changed and the app build can be skipped. Markdown and spelling checks still run for ordinary Markdown edits. The packaged help in `docs/portable.md` requires a Windows build. Adding code removes `skip:ci` on the next update. Adding the label by hand cannot suppress any checks.

The [label workflow](../.github/workflows/labels.yml) runs on [`pull_request_target`](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#pull_request_target), even during a merge conflict. It fetches two scripts anonymously from the public repository at the trusted default branch commit. Only the [label script](../.github/pr_labels.py) receives the write token. It reads both sides of renames from GitHub and never runs PR code or downloads PR artifacts.

Updates run one at a time per PR. Each run makes up to three attempts. If the head or base changes, the script checks the new revision. After a failed API call it waits one or two seconds and reads the current labels again. If the revision changes on all three attempts or the file list remains incomplete, the script clears only `skip:ci` and fails. Check the next run for the latest labels. If GitHub still rejects reads or writes, rerun the job when the API recovers.

The checks choose jobs from the Git diff independently. Record fork and conflict trials in [#52](https://github.com/harshitthek/Gliscor/issues/52).

## Add a swipe regression

The browser and Rust suites both read [swipes.json](../tests-web/swipes.json). A path is a sequence of vertical positions from 0 at the top to 1 at the bottom. Each entry starts from an explicit level.

```json
{ "name": "half up", "level": 50, "path": [0.75, 0.25], "expected": 80 }
```

For a report-rate bug, add the same path with intermediate points. For a boundary bug, include the value immediately below the threshold and the exact boundary. For a delayed write, exercise [the runtime tests](../src-tauri/src/runtime/tests.rs) with a simulated recipient. Check both the displayed level and the final write.

## Review a screenshot change

The [Slint verifier](../native/README.md#build-and-check) uses fixed device replies and freezes motion for Preview, calibration, the zone editor, Windows settings and high contrast with keyboard focus on Settings. It captures each at 640 × 490 and 920 × 630. Picker animation has its own timing checks. The Edge test clips the Calibrate label while its accessible name stays intact. It compares screenshots from the same browser session so font differences between Windows and other systems stay out of the Slint check.

1. Open the failed Windows job. Find the screen, dimensions and changed rectangle in **Compare frozen Windows Slint screens**. Download `Slint-differences-<commit>` from that run. The commit is the tested merge on a pull request.
2. Open the matching folder, for example `contrast-640x490`. Compare `expected.png` and `actual.png` at 100%. Pink pixels in `difference.png` mark changes over eight levels in any color or alpha channel. Check label ends, both meters and the entire focus outline. A missing or unreadable frame fails by name. Check the original `Slint-screens` artifact for capture problems.
3. For an intentional change, compare two runs on the Windows 2025 runner with the software renderer at scale 1. Review both sizes. If they disagree, investigate the variation first. Keep the [existing references](../tests-web/baselines/windows-slint) until the change is understood.
4. Copy only the reviewed frames from `Slint-screens` under their original names. For example, replace `tests-web/baselines/windows-slint/settings-640.png` with `settings-640.png` from the reviewed capture. Run `python -B tests-web/visuals.py native/captures native/captures/differences` against a fresh capture. Include the reason, source run and before/after images in the PR. CI never updates references.

The original references came from [Windows on main](https://github.com/harshitthek/Gliscor/actions/runs/53126688863) and matched the [independent PR run](https://github.com/harshitthek/Gliscor/actions/runs/53120398275). Review the workflow in [#73](https://github.com/harshitthek/Gliscor/issues/73). Physical displays and screen readers are covered by [#38](https://github.com/harshitthek/Gliscor/issues/38).

## Slint background checks

On Windows, run `pwsh -File native/verify-background.ps1` after building the Slint release executable. It uses in-memory settings, an isolated instance name and no device workers. Each of five cycles feeds decoded frames through the Windows input listener and Slint contact callback while the window is unloaded. A swipe must move Preview volume by 30 points, finish with no contacts and request no device writes.

All five cycles enforce a private working set below 20 MiB for Gliscor. Cycles 1, 3 and 5 also check the process tree twice while hidden, then launch a second copy to restore the first through the Windows mutex and event. Cycles 2 and 4 restore from the tray.

Running `gliscor-slint.exe --verify-background` alone checks the main process and simulates activation. Keep the [laptop results](https://github.com/harshitthek/Gliscor/issues/75) separate.

1. On the same laptop and power plan, compare the previous build and the candidate with identical settings. Verify that closing quits by default. Enable **Close to tray only**, check unsaved edits, then customize each shortcut separately. Swap the keys, test duplicate and gesture conflicts, then try a second key reserved by another app. Confirm both previous assignments still work and any new reservation was released. Check Cancel, Reset defaults, disabling and re-enabling shortcuts and persistence after restart. Confirm a second launch restores the window with the same process ID.
2. Find the main process ID in Task Manager. Run the following command separately for `open`, `minimized` and `background`, first idle and then during equivalent swipes. Use the same process for all three states. Repeat in Live on supported hardware. Restore original levels and preferences.

   ```powershell
   ./native/profile-background.ps1 -RootId 1234 -State background -Samples 10
   ```

3. Report peak sampled private bytes across the tree, CPU as a percentage of one core and thread context switches. CPU and switch rates are blank across process changes. Context switches are only a scheduling proxy. For wakeups and latency, use a Windows Performance Recorder trace with CPU usage and input events. Compare the same physical swipe to the first output change with the window open and hidden. Report the median and p95, device, power plan and sample count. Exclude the first run and flag any regression for investigation.
4. Pause during a swipe, sleep and wake, then resume. A new action needs a lift. Check the on-screen meter, tray restore and conflict messages. Quit while hidden, check that the app and level reader exited and verify the shortcuts and pointer work normally.

## Physical Windows checklist

Record the commit, laptop model, Windows build, audio output, panel and any attached mouse. Before testing Live, note the original volume, mute state and brightness. Use small changes and restore them afterward.

| Check | Expected result |
| --- | --- |
| Preview each side, then start in the middle | Only contacts beginning inside an active strip change a preview meter. Windows levels stay unchanged. |
| Add a second finger or click during a swipe | The gesture stops until lift. Ordinary two-finger scrolling still works. |
| Calibrate, discard, then calibrate and apply | Only the applied tuning survives restart. |
| Edit a split, try a diagonal corner and close with **Done** | One region wins or none. The editor discards unkept changes. |
| Save a zone with **Keep zones** and **Apply changes**, then reopen it | The saved assignment returns. Preview displays commands without sending them. |
| Try a 32% track swipe in a supported player | Two track requests. A toggle fires once per swipe. |
| Try a harmless shortcut with two empty editor windows, then switch away and back mid-swipe | Switching windows cancels the pending shortcut. Check both windows for unintended input. |
| Adjust each Live level with the window minimized | The intended Windows control changes. Volume adjustments preserve mute. |
| In Preview, turn on **Hold pointer during swipes**. Set the left edge to **On touch** with no delay and turn right hold off. Try both edges, choose **Apply changes**, then switch to Live. | Preview shows **Would hold pointer** only on the left. Live holds on the left. Both edges still adjust their assigned levels. |
| Set left travel to 10% and delay to 200 ms. Choose **Apply changes**. In Live, reverse a swipe and try a split left edge. | Movement stops only after the threshold and delay. Reversing keeps the hold. Both assigned halves follow the same rule. |
| Try lift, Esc, a second finger, a click, tray pause and connecting an external mouse during a hold | Movement returns. Another mouse remains usable. An interrupted swipe needs a clean lift before the next hold. |
| Lock, unlock, sleep and resume | A previous contact cannot produce a new adjustment. |

Mark unsupported hardware and untested cases explicitly. Include actual values and attempted gestures in a [device report](../SUPPORT.md).
