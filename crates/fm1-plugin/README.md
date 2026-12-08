# FM-1 Tether: the FM-1 as a plugin (AU, VST3, CLAP)

> This is the plugin of [fm1-emu](https://github.com/joakimeriksson/fm1-emu) by Joakim Eriksson
> (MIT), as changed in the fork [fm1-emu-tether](https://github.com/GurYN/fm1-emu-tether). It adds
> [a real FM-1 as the panel](#a-real-fm-1-as-the-panel-tether), with the
> [TETHER Terminal](https://github.com/GurYN/fm1-tether) firmware in the FM-1, and a firmware
> browser.
>
> It has its own name and identity, so it installs beside the original and a DAW lists both:
>
> | | The original | This fork |
> |---|---|---|
> | Name in the DAW | FM-1, by fm1-emu | **FM-1 Tether**, by fm1-emu-tether |
> | Files | `FM-1.component`, `.vst3`, `.clap` | `FM-1-Tether.component`, `.vst3`, `.clap`, `.app` |
> | AU codes | `aumu Fm1s Fm1e` | `aumu Fm1t Teth` |
> | CLAP id | `io.github.joakimeriksson.fm1-emu` | `io.github.guryn.fm1-emu-tether` |
>
> A DAW project made with one does not open in the other; move a setup between them with
> **Export save…** and **Load firmware / save…** (`.fm1save`). The two share their folders:
> the controller profiles and `fm1-emu` in the Music folder.

The emulator as an instrument in a DAW: load a firmware package (`.fwsc`) or a shared setup (`.fm1save`) in the plugin’s
window, play it from the host's MIDI, and play its panel with the mouse. It's the same panel as
on the page, so an SMK-37 package gets the SMK-37's.

![FM-1 Tether: the panel in the FM-1's own proportions, the firmware browser beside it](../../docs/media/tether/window-browser.png)

*The plugin's window: the panel in the FM-1's own proportions and colours, and the firmware browser beside it. The firmware that runs is bgirl-fm1 by Doug Smith.*

| Format | For | Built by |
|---|---|---|
| AU (v2) | Logic, GarageBand, and other Mac hosts | clap-wrapper |
| VST3 | Ableton Live, Cubase, FL Studio, Reaper, Bitwig, Studio One… | clap-wrapper |
| CLAP | Bitwig, Reaper, FL Studio, Studio One… | nih-plug (Rust) |

One plugin is written in Rust as a CLAP with [nih-plug](https://github.com/robbert-vdh/nih-plug),
built without its VST3 bindings (they are GPL). [clap-wrapper](https://github.com/free-audio/clap-wrapper)
makes the AU and the VST3 of it, each carrying the CLAP in its bundle on macOS; on Windows the
VST3 loads the CLAP from the CLAP folder beside it. Every part is permissively licensed:

| Part | Licence |
|---|---|
| this plugin | MIT |
| nih-plug | ISC |
| clap-wrapper and the CLAP SDK | MIT |
| Apple's AudioUnitSDK | Apache-2.0 |
| Steinberg's VST3 SDK (3.8 and later) | MIT |

## Build and install (macOS)

```sh
tools/build_plugin.sh
```

You need Rust, CMake and Ninja (`brew install cmake ninja`). The script builds the CLAP, then the
AU and the VST3 (clap-wrapper downloads the SDKs it needs on the first run). It signs them ad hoc,
installs them in `~/Library/Audio/Plug-Ins/{Components,VST3,CLAP}` and runs Apple's AU validator
(`auval -v aumu Fm1t Teth`). Add `NO_INSTALL=1` to only build them, into `target/plugin/`.
`UNIVERSAL=1` builds them for Apple silicon and Intel Macs at once, as the release does; it needs
both Rust targets (`rustup target add aarch64-apple-darwin x86_64-apple-darwin`).

A host that is already running doesn't see the new build: GarageBand and Logic look for plugins
when they start, so quit them (⌘Q) and open them again.

**Steinberg's validator and test host** are built from the VST3 SDK that clap-wrapper downloaded.
The SDK wants a full Xcode, so `XCODE_VERSION` stands in for one when only the Command Line Tools
are installed:

```sh
cd target/plugin
XCODE_VERSION=16.0 cmake -S build/cpm/vst3sdk -B vst3sdk-build -G Ninja -DXCODE_VERSION=16.0 \
  -DCMAKE_BUILD_TYPE=Release -DSMTG_ENABLE_VST3_PLUGIN_EXAMPLES=OFF -DSMTG_ENABLE_VSTGUI_SUPPORT=OFF
cmake --build vst3sdk-build --target validator editorhost
vst3sdk-build/bin/Release/validator ~/Library/Audio/Plug-Ins/VST3/FM-1-Tether.vst3   # 47 tests pass
open vst3sdk-build/bin/Release/editorhost.app --args ~/Library/Audio/Plug-Ins/VST3/FM-1-Tether.vst3
```

An ad hoc signature is enough on the Mac that built the plugin. To give it to others, it has to be
signed with an Apple Developer ID and notarized.

## Build and install (Windows, x86-64)

```powershell
tools\build_plugin.ps1
```

You need Rust (the MSVC toolchain), Visual Studio Build Tools with the C++ workload, CMake and
git. With winget:

```powershell
winget install Rustlang.Rustup Kitware.CMake Git.Git
winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The script builds the CLAP (the cdylib, `fm1_plugin.dll`, is `FM-1-Tether.clap`), then the VST3 around
it with clap-wrapper (CMake picks the newest Visual Studio it finds, the Build Tools included, so
no vcvars is needed; the SDKs are downloaded on the first run). It installs both in the per-user plugin folders, no administrator
needed: `%LOCALAPPDATA%\Programs\Common\VST3\FM-1-Tether.vst3` and `…\Common\CLAP\FM-1-Tether.clap`. Set
`$env:NO_INSTALL = 1` to only build them, into `target\plugin\`.

Unlike the macOS bundles, the Windows VST3 doesn't carry the CLAP: when a host loads it, it
loads `FM-1-Tether.clap` from a CLAP folder (`C:\Program Files\Common Files\CLAP`,
`%LOCALAPPDATA%\Programs\Common\CLAP`, or a folder in `CLAP_PATH`). So the two files go
together, and a VST3 host needs the CLAP installed even if it doesn't host CLAPs itself. A DAW
that doesn't scan the per-user VST3 folder gets `FM-1-Tether.vst3` in
`C:\Program Files\Common Files\VST3` instead (and `FM-1-Tether.clap` in `…\Common Files\CLAP`), or its
settings get the per-user folder added to the plugin paths.

**Steinberg's validator** is built from the SDK that clap-wrapper downloaded, and `CLAP_PATH`
lets it find the CLAP that was built but not installed:

```powershell
cmake -S target\plugin\build\cpm\vst3sdk -B target\plugin\vst3sdk-build -A x64 `
  -DSMTG_ENABLE_VST3_PLUGIN_EXAMPLES=OFF -DSMTG_ENABLE_VSTGUI_SUPPORT=OFF -DSMTG_ENABLE_VST3_HOSTING_EXAMPLES=ON
cmake --build target\plugin\vst3sdk-build --config Release --target validator
$env:CLAP_PATH = "$PWD\target\plugin"
target\plugin\vst3sdk-build\bin\Release\validator.exe target\plugin\FM-1-Tether.vst3   # 47 tests pass
```

The build is not code-signed; Windows hosts load unsigned plugins. REAPER and Waveform scan the
per-user folders by default, so the plugin shows up after their next plugin scan.

## Releases

The plugin is released with the rest of the emulator (`.github/workflows/release.yml`, on a tag
`v<version>`; [docs/releases/README.md](../../docs/releases/README.md) has the steps). Its
version, in this crate's `Cargo.toml`, is the workspace's. On an Apple silicon runner the
workflow:
1. runs the tests;
2. builds and installs the plugin for Apple silicon and Intel (`UNIVERSAL=1`) and runs Apple's
   AU validator on both (Intel through Rosetta);
3. builds Steinberg's validator and runs it on the VST3;
4. packages the zip (`tools/package_plugin.sh`: the three plugins and an `INSTALL.txt`).

On a Windows runner it runs the tests, builds the CLAP and the VST3 (`tools\build_plugin.ps1`),
runs Steinberg's validator and packages `fm1-plugin-<version>-windows-x86_64.zip`
(`tools\package_plugin.ps1`: the two plugins and an `INSTALL.txt`), unsigned.

Without signing secrets the macOS release is unsigned (`INSTALL.txt` gives the command that lets macOS
open it). With these repository secrets it's signed with a Developer ID and notarized:
- `MACOS_CERTIFICATE`: a "Developer ID Application" certificate as a base64 `.p12`;
- `MACOS_CERTIFICATE_PASSWORD`: its password;
- `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD`: an app-specific password, for
  notarization.

Locally, `SIGN_IDENTITY="Developer ID Application: …" tools/build_plugin.sh` then
`tools/package_plugin.sh` does the same.

## Using it

- **Load firmware / save…** opens a `.fwsc` package or a shared `.fm1save` setup from the browser
  or another plugin instance. Importing a save restores its firmware, patches and settings,
  including when the same firmware is already running. For a browser backup that omits
  bring-your-own firmware, load the matching `.fwsc` first, then import the `.fm1save`.
  Invalid imports leave the current setup intact.
  On a Mac, keep the files outside Desktop, Documents, Downloads and iCloud Drive: macOS keeps a
  DAW's plugin host out of those folders without asking, and the load fails with "Operation not
  permitted". `~/Music` or any other folder in your home works.
- **Browse firmwares…** lists the community firmwares that run here (the page's list, which
  follows [the FM-1 Firmware Hub](https://thefirmwarehub.com/)'s), with a search, in a panel that opens
  beside the FM-1's: the window grows by its width. Choose one and
  **Fetch and load**: its package is fetched, kept in your Music folder's `fm1-emu/firmwares`, and
  loaded. Its card shows the firmware's screen where the page has a picture of it (the emulator's
  own, asked when the firmware is chosen and kept a week). The list is read from the network at most once a day (or on **Refresh**) and kept
  there too, so the firmwares already fetched load with no network.
- **Panel** chooses between two drawings of the FM-1: **Large screen**, the emulator's own, with the
  screen at twice its size to be read, and **As the FM-1**, in the instrument's proportions (measured
  on a straight-on picture of one). It is kept for every project.
  ![The large-screen panel](../../docs/media/tether/window-large.png)

  *Large screen, in grey. As the FM-1, in black and green, is the picture at the top.*
- **Colour** gives the panel the colours of your own FM-1 (grey, cool gray, black, orange, black and
  green, purple, white and blue). It is kept for every project.
- **Export save…** captures the running firmware and its latest flash changes as a `.fm1save`.
  Send it to someone else, import it in the browser, or open it in another VST3/AU/CLAP instance.
  It waits for flash writes to finish and writes the file in the background. Edits held only in
  firmware RAM still need the firmware’s own Save command first. A shared file includes the
  firmware, so its redistribution licence applies.
- **DAW projects** still keep the firmware and the flash sectors it writes, so your patches come
  back when the project reopens. Exporting a file also refreshes this project-state copy.
- **MIDI** from the host goes to the MIDI IN jack. **MIDI channel** moves channel messages to one
  channel; M-VAVE's own firmware listens on 2.
- **Master** is the panel's MASTER pot, and a host parameter you can automate.
- **CPU clock** is the emulated chip's clock: 240 MHz by default (the chip's nominal clock),
  or 120, 160, 320 or 400. Most of a firmware's cost grows with the clock, so a lower one lets a
  heavy firmware keep up on a slower computer (CS-1 and FM-106 run about 1.3x as fast at 160 MHz
  as at 240, 1.5x at 120, with the same sound), as long as the firmware still gets its work done.
  A higher one gives a firmware that runs out of time more; the emulator runs one
  instruction a cycle, while the chip runs some in pairs. Changing it restarts the firmware,
  keeping its flash.
- **The panel** works as on the page:
  - a key or button is held while pressed, and a drag across the keys plays a glissando;
  - a knob turns when you drag it up or down, or scroll over it;
  - on the SMK-37 the pads, faders and wheels work too.
- **Record** writes the FM-1's output to a WAV (44.1 kHz, 16-bit) in your Music folder's
  `fm1-emu`, until you press Stop.
- **The status bar** shows the emulation's speed against real time, and counts the frames that
  came late when the computer couldn't keep up.
- **Lead** is how far ahead of the host the firmware runs beyond one host block, 23, 12 or
  6 ms. See "Latency" below.

## A real FM-1 as the panel (TETHER)

Work in progress, macOS only so far. An FM-1 running the
[TETHER Terminal](https://github.com/GurYN/fm1-tether) firmware becomes the panel, the screen and
the lights of the plugin: one FM-1 on the desk, one firmware per track, and the hardware behaves
as if the firmware of the selected track were installed in it. The sound stays on the computer.

The firmware, the protocol and its measurements are in
[fm1-tether](https://github.com/GurYN/fm1-tether); this plugin is the computer's half. To set
it up:

1. Build the Terminal in fm1-tether (`./build.sh`) and flash `app/build/tether.fwsc` to the
   FM-1. Its screen shows `TERMINAL 0.1.0`.
2. Build and install this plugin (`tools/build_plugin.sh`, [above](#build-and-install-macos)).
3. Copy fm1-tether's `profiles/tether-terminal.json` to
   `~/Library/Application Support/fm1-emu/controllers/`.
4. In the DAW, put **FM-1 Tether** on a track and choose the controller profile
   **TETHER Terminal** in it. Select the track: the FM-1 shows the firmware browser, or the
   firmware the instance runs.

How it works:

- **The panel** comes through the host as MIDI on channel 16, so the instance on the selected
  track gets it.
- **The screen and the lights** go straight from the plugin to the FM-1: the plugin opens the
  FM-1's MIDI port itself (or its serial port, where the host's sandbox allows it). One bridge
  thread serves all the instances of a process.
- **Which instance has the FM-1** is settled by a numbered heartbeat: the plugin pings the FM-1,
  the FM-1 answers through the host, and only the instance on the selected track hears the
  answer. While the host plays, the ping goes out only when the panel is touched, at most once a
  second, so a recorded take holds little more than the notes.
- **MASTER** acts by pickup: after a track change the pot does nothing until it reaches the
  level that instance had. The level is kept with the project.
- **The firmware browser on the FM-1**: press OCT− and HOME together. SELECT turns through the
  list (OCT− and OCT+ a page), KNOB 1 changes the kind, PLAY fetches and loads the firmware, HOME
  goes back. REC shows the chosen firmware's screen in place of the list, its name under it (SELECT
  still turns through the firmwares, a screen each); REC again is the list. EDIT finds: the keys type a word (the
  page draws them with their letters; the last key takes a letter back) and the list is the
  firmwares that have it; EDIT again and the keys play again. The keys play the firmware that runs
  the rest of the time. An instance with no firmware shows the
  browser as soon as its track is selected. (A press of OCT− or HOME alone reaches the firmware
  0.12 s late: it waits for the other.)
  ![The firmware browser on the FM-1's screen: the list, finding a word, a firmware's screen](../../docs/media/tether/fm1-pages.png)

  *The browser on the FM-1's own screen: the list, finding a word with the keys, and a firmware's screen before it is loaded (ABYSS by Tentacle).*
- In Logic Pro, leave input monitoring off on the tracks that are not selected.
- The bridge logs to `fm1-tether.log` in the process's temporary folder.

To build the plugin, keep a checkout of fm1-tether beside this repository, in a folder named
`fm1-tether`: the plugin takes its `tether-host` crate from there (`../fm1-tether/host`).

```
projects/
  fm1-emu-tether/
  fm1-tether/
```

`tools/build_plugin.sh` also builds **FM-1-Tether.app**, the plugin as a standalone application
(clap-wrapper's), and installs it in `~/Applications`. Its icon is drawn by `tools/plugin_icon.sh`. It needs Xcode, not only the command line
tools.

## How it runs

The firmware makes its audio in DMA halves, and how long a half takes to emulate varies. So the
machine runs on a thread of its own, a little ahead of the host:
- **Frames:** it keeps a ring of its 44.1 kHz frames one host block plus the lead (1024, 512
  or 256 frames) ahead of what the host has taken.
- **MIDI timing:** host MIDI arrives stamped with the frame it belongs to, and the machine takes
  it when it reaches that frame. A note sounds where the host placed it, and the delay is a
  constant the plugin reports to the host as its latency, so the host compensates for it.
- **Sample rate:** the output is resampled to the host's rate.

**Latency.** The host makes up the reported latency for notes it places itself: a sequenced
note lands where it was put. A note played live hears all of it, plus the host's own buffers,
plus the time the firmware itself takes. At a 512-frame host buffer and the 23 ms lead that is
about 35 ms (lead and block) + 12 ms (the host's output block) + the firmware's own, 50 ms or
more. Three things bring it down:
- the host's buffer size: 128 frames takes the host's share from 24 ms to 6 ms;
- the lead: 6 ms instead of 23 takes off 17 ms, when the emulation keeps up; "frames late" in
  the status bar says when it does not, and the lead goes back up. The machine takes a new
  lead at once; the host is told the new latency through a restart request, which the AU
  wrapper does not act on, so an AU host (Logic, GarageBand) keeps compensating by the old
  figure for sequenced notes until the plugin is loaded again. VST3 and CLAP hosts take it
  at once;
- the firmware: its own key scan and DMA half buffer, as on the device. Measured in the
  emulator at 240 MHz, a note to its first sample: Felucca 6–8 ms, Melodee 7 ms, Golana and
  Caravel 4–5 ms, FOMAJAM 38 ms, CS-1 and 386DX 45–60 ms (their own attack included).
With a 128-frame buffer and the 6 ms lead a Felucca note sounds about 20 ms after the key.

**A host that takes no audio:** some hosts show the window without processing audio, such as
Steinberg's test host, or a track that isn't playing. If the host hasn't taken any frames for
50 ms, the machine runs on in real time, as the device would. Its audio is dropped and not
counted, so the host's stamps still line up when it takes frames again.

**Load:** one instance takes about one CPU core. The slowest firmwares run at 1.4–1.7x real time
on an Apple Silicon Mac (most at 3–6x) at the default 240 MHz, so keep two or three heavy
instances per project. The CPU clock moves the cost (X0X on an M4 Pro: 2.3x real time at
240, 1.7x at 320, 1.3x at 400); a heavy firmware that comes late can run at 160 or 120.

`cargo test --release` (here) runs a firmware on the machine's thread. It checks that a stamped
note sounds on time, and that the firmware boots and draws its screen when nothing takes its
audio. It uses `reference/firmwares/felucca.fwsc` (`node tools/fetch_firmwares.mjs`);
`FM1_TEST_FW=<id>` picks another firmware for the second test.

## Tested

| Check | Result |
|---|---|
| Apple's AU validator (`auval`) | passes: rendering at 11.025–192 kHz, latency, state, the window |
| Steinberg's VST3 validator | 47 of 47 tests pass |
| GarageBand | AU: loads a firmware and runs; the window's redraw on reopening is fixed but not yet seen there |
| Steinberg's editorhost | VST3: the window draws, firmwares boot and react to the panel |
| Logic, Ableton, REAPER, Bitwig | not yet tried |
| Windows (x86-64) | builds with `tools\build_plugin.ps1`; the crate's 12 tests and Steinberg's validator (47 of 47) pass on Windows 11 |
| REAPER 7.84, Waveform Free 14 (Windows 11) | VST3: both find it in the per-user folder, load Felucca through the file dialog and play it from the panel and MIDI (3.4x real time on this PC) |
| Linux | not built yet: nih-plug and clap-wrapper support it, but the build scripts are macOS and Windows only |

## Testing portable saves locally

```sh
node tools/fetch_firmwares.mjs felucca
cargo test --manifest-path crates/fm1-plugin/Cargo.toml --release --locked
node tools/check_plugin_save_interop.mjs
env NO_INSTALL=1 tools/build_plugin.sh
```

The interoperability check uses the real browser codec at `web/persistence.js` and the real
plugin engine. Until the browser save PR is merged, pass a local copy of its `persistence.js`
as the first argument. The tests also cover a browser-generated format fixture with synthetic
bytes, rejected malformed saves, same-firmware replacement, live SPI snapshots and XIP restoration.
The build command creates local bundles in `target/plugin` without changing installed plugins.

The local AU smoke check loads the built bundle directly, renders audio and round-trips
project state without installing it:

```sh
clang++ -std=c++17 tools/check_plugin_au.cpp -framework AudioToolbox -framework CoreFoundation -o /tmp/fm1-check-au
/tmp/fm1-check-au "$PWD/target/plugin/FM-1-Tether.component"
```

This checks the AU API; the new file dialogs still need an interactive DAW check.
