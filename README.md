# fm1-emu-tether

**FM-1 Tether** is an instrument plugin (AU, VST3, CLAP) and an application for macOS that runs the
community's firmwares for the **M-VAVE FM-1**, and takes a real FM-1 as its panel, its screen and its
lights. One FM-1 on the desk, one firmware on each track of the DAW: the hardware behaves as if the
firmware of the selected track were installed in it. The sound stays on the computer.

It is a fork of [fm1-emu](https://github.com/joakimeriksson/fm1-emu) by Joakim Eriksson, the FM-1
emulator: the emulation, the page and the plugin it starts from are his work and his contributors'
([Credits](#credits)).

![FM-1 Tether: the panel in the FM-1's own proportions, the firmware browser beside it](docs/media/tether/window-browser.png)

*The plugin's window: the panel in the FM-1's own proportions and colours, and the firmware browser
beside it. The firmware that runs is bgirl-fm1 by Doug Smith.*

**Status: work in progress.** It works in Logic Pro on macOS with a real FM-1. Nothing is released:
it is built from this repository's `tether-probe` branch.

## The two halves

| Repository | What it holds | Runs |
|---|---|---|
| **fm1-emu-tether** (this one) | the FM-1 Tether plugin and application, with the bridge to the FM-1 and the firmware browser | on the computer |
| [**fm1-tether**](https://github.com/GurYN/fm1-tether) | the TETHER Terminal, the firmware that makes the FM-1 a terminal; the protocol and its Rust crate | in the FM-1 |

The plugin works without an FM-1 too: its panel is played with the mouse, or from any MIDI
controller.

## What it adds to fm1-emu's plugin

| | |
|---|---|
| **A real FM-1 as the terminal** | Its keys, buttons, encoders and MASTER play the firmware of the selected track; its screen and its lights are that firmware's. Change track, and the FM-1 follows. |
| **A firmware browser in the window** | The community's firmwares that run here, with a search, their kind, a picture of each one's screen, and its maker's repository. Choose one: it is fetched, checked against the list's SHA-256, kept and loaded. |
| **The same browser on the FM-1's screen** | Worked from the FM-1's own panel, with a search typed on its keys and a look at a firmware's screen before it is loaded. |
| **The FM-1's proportions and colours** | The panel as the instrument is, in its seven colours, beside the emulator's drawing with the screen at twice its size. |
| **An application** | `FM-1-Tether.app`, the plugin without a DAW. |
| **Its own identity** | It is named FM-1 Tether and installs beside the original FM-1 plugin; a DAW lists both. |

## What you need

- A Mac. It is tested in Logic Pro; the AU, the VST3 and the CLAP are built, and the application.
- To build: Rust, CMake and Ninja (`brew install cmake ninja`), and Xcode for the application's menu.
- For the FM-1 as the terminal: an M-VAVE FM-1 and a USB cable, the
  [TETHER Terminal](https://github.com/GurYN/fm1-tether) flashed to it, and a checkout of
  [fm1-ctl](https://github.com/charlesvestal/fm1-ctl) to build that firmware.

## Build and install

The plugin takes one crate from fm1-tether, so the two repositories sit side by side:

```
projects/
  fm1-emu-tether/     this repository, on its tether-probe branch
  fm1-tether/
```

```sh
git clone --recurse-submodules -b tether-probe https://github.com/GurYN/fm1-emu-tether.git
git clone https://github.com/GurYN/fm1-tether.git
cd fm1-emu-tether
tools/build_plugin.sh
```

The script builds the CLAP, the AU, the VST3 and the application, signs them ad hoc, installs them
in `~/Library/Audio/Plug-Ins` and `~/Applications`, and runs Apple's AU validator. A DAW that is
running sees the new build once it is quit and opened again.

## Set up the FM-1

1. Build the Terminal in fm1-tether (`./build.sh`) and flash `app/build/tether.fwsc` to the FM-1
   with M-Flasher. Its screen shows `TERMINAL 0.1.0`.
2. Copy fm1-tether's `profiles/tether-terminal.json` to
   `~/Library/Application Support/fm1-emu/controllers/`.
3. In the DAW, put **FM-1 Tether** on an instrument track. In its window, choose the controller
   profile **TETHER Terminal**.
4. Select the track. The FM-1 shows the firmware browser, or the firmware the instance runs.

In Logic Pro, leave input monitoring off on the tracks that are not selected: with it on, a track
takes the panel without having the screen.

## Using it

### The window

- **Load firmware / save…** opens a `.fwsc` package or a shared `.fm1save` setup.
  **Export save…** writes the running firmware with its patches and settings to one file.
- **Browse firmwares…** opens the browser beside the panel; the window grows by its width. A
  full dot before a name: the package is on this Mac already and loads with no network.
- **Panel** chooses **As the FM-1**, the instrument's own proportions, or **Large screen**, the
  emulator's drawing with the screen at twice its size.
- **Colour** gives the panel one of the FM-1's colours: grey, cool gray, black, orange, black and
  green, purple, white and blue. Panel and Colour are yours, kept for every project.
- **Controller** chooses what plays the panel: the TETHER Terminal, or another MIDI controller's
  profile.
- The DAW's project keeps the firmware and what it saved, so a song opens again with its sounds.

![The large-screen panel](docs/media/tether/window-large.png)

*Large screen, in grey.*

### The browser on the FM-1

Press **OCT−** and **HOME** together to open it. An instance with no firmware shows it as soon as
its track is selected.

| Control | What it does |
|---|---|
| SELECT (or ALGORITHM, PRESETS) | turns through the list, a firmware a detent |
| OCT−, OCT+ | a page up, a page down |
| KNOB 1 | the kind: synth, drums, groove… |
| EDIT | finds: the keys type a word, and the list is the firmwares that have it. The page draws the keys with their letters; the last key takes a letter back. EDIT again: the keys play again |
| REC | the chosen firmware's screen in place of the list. SELECT still turns through the firmwares. REC again: the list |
| PLAY | fetches the firmware if it is not here, and loads it |
| HOME | back to the firmware that runs |

![The firmware browser on the FM-1's screen: the list, finding a word, a firmware's screen](docs/media/tether/fm1-pages.png)

*The browser's three pages: the list, finding a word with the keys, and a firmware's screen before
it is loaded (ABYSS by Tentacle).*

The keys play the firmware that runs while the browser is open, except while EDIT finds. A press of
OCT− or HOME alone reaches the firmware 0.12 s late: it waits for the other.

## How it works

```
 FM-1 (TETHER Terminal)                         computer
 ┌────────────────────┐   USB MIDI, channel 16   ┌─────┐   selected track   ┌──────────────────┐
 │ keys, buttons,     │ ───────────────────────► │ DAW │ ─────────────────► │ FM-1 Tether      │
 │ encoders, MASTER   │                          └─────┘                    │ (a firmware)     │
 │                    │   SysEx frames, straight to the FM-1                │                  │
 │ screen, lights     │ ◄────────────────────────────────────────────────── │ bridge           │
 └────────────────────┘                                                     └──────────────────┘
```

- **The panel goes through the DAW**, as MIDI on channel 16, so the instance on the selected track
  gets it, like any keyboard's notes.
- **The screen and the lights do not**: the plugin opens the FM-1's MIDI port itself and sends the
  screen as the rectangles that changed. One bridge serves every instance of a process.
- **Which instance has the FM-1** is settled by a numbered heartbeat: the plugin pings the FM-1,
  the FM-1 answers through the DAW, and only the instance on the selected track hears the answer.
- **MASTER acts by pickup**: after a track change the pot does nothing until it reaches the level
  that track had.

The protocol and its measurements on a real FM-1 are in
[fm1-tether](https://github.com/GurYN/fm1-tether#the-protocol).

## The firmwares

The browser's list is the one fm1-emu publishes for its page, which follows
[The Firmware Hub](https://thefirmwarehub.com/). It is read from the network at most once a day and
kept in the Music folder's `fm1-emu/firmwares`, with the packages fetched and the pictures of their
screens. Each firmware is its maker's work, under its own licence: the browser names the maker and
links the repository.

## Known limits

- macOS only so far, and tested in Logic Pro only.
- One process at a time has the FM-1: two DAWs, or a DAW and the application, would both claim it.
- While the DAW plays, the heartbeat goes out only when the panel is touched, at most once a second:
  a track change shows on the FM-1 at the first gesture.
- The sound comes out of the computer, not of the FM-1.

## More

- [crates/fm1-plugin/README.md](crates/fm1-plugin/README.md): the plugin in detail (formats, build
  options, signing, latency, tests).
- [README-fm1-emu.md](README-fm1-emu.md): the original project's README, as it was when this fork
  left it: the emulator, its page, the SMK-37, the command-line tools. Its links to the page, the
  downloads and the releases lead to the original, whose plugin is named FM-1.
- [fm1-tether](https://github.com/GurYN/fm1-tether): the Terminal, the protocol.

## Licence

MIT, as fm1-emu (`LICENSE`, kept as it is). The firmwares are their makers' and are not part of
this repository. [README-fm1-emu.md](README-fm1-emu.md#licences) has the licences of the libraries
the emulator and the plugin are built with; this fork adds `ureq` and `image-webp` (MIT or
Apache-2.0), `midir` and `objc` (MIT), `serialport` (MPL-2.0) and fm1-tether's `tether-host` (MIT).

## Credits

- [fm1-emu](https://github.com/joakimeriksson/fm1-emu) by Joakim Eriksson and its contributors: the
  emulator, the plugin this one starts from, the firmware list and the pictures of the firmwares'
  screens its page publishes.
- [The Firmware Hub](https://thefirmwarehub.com/) by zvenson: the list of community firmwares
  (CC BY 4.0), which fm1-emu's list follows.
- [fm1-base](https://github.com/charlesvestal/fm1-ctl), from fm1-ctl, and Felucca by Leo Kuroshita
  (Hügelton Instruments): what the Terminal in the FM-1 is built on.
- The community's reverse engineering of the FM-1, which fm1-emu is built on:
  [AL-255/FM-1-RE](https://github.com/AL-255/FM-1-RE),
  [ip2k/lunar-modulator](https://github.com/ip2k/lunar-modulator), kagaimiq's
  [jielie](https://kagaimiq.github.io/jielie), the hardware layer of
  [hugelton/Felucca](https://github.com/hugelton/Felucca) and
  [awesome-fm-1](https://github.com/cicloid/awesome-fm-1).
- Every firmware author, for publishing their work.
