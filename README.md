<div align="center">

<img src="res/radio-playing-symbolic.svg" width="96" alt="">

# CosmoBGRadiosPlayer

**Bulgarian radio, one click away in your top bar.**

A tiny, native [COSMIC™](https://system76.com/cosmic) panel applet that streams nine Bulgarian
radio stations (Radio Nova, Radio 1, BG Radio, Energy and more), showing the song and album cover as they play.

![Rust](https://img.shields.io/badge/Rust-1.93%2B-b7410e?logo=rust&logoColor=white)
![COSMIC](https://img.shields.io/badge/COSMIC-panel%20applet-6acad8)
![GStreamer](https://img.shields.io/badge/audio-GStreamer-e81e63)
![License](https://img.shields.io/badge/license-GPL--3.0-blue)

<br>

<img src="docs/screenshot.png" width="360" alt="The popup on Radio Nova: station dropdown with logo, LIVE badge, now playing, stop button and volume slider">
&nbsp;&nbsp;
<img src="docs/stations.png" width="360" alt="The station dropdown open, listing all nine stations with their logos">

</div>

---

## ✨ Features

- 📻 **Lives in the panel.** It's a real COSMIC applet built with `libcosmic`, not a tray hack or a web view.
- 🎛️ **9 stations** in a dropdown, each with its own logo.
- 🎵 **Live song and album cover**, updated every 20 seconds.
- 🔴 **LIVE badge**, plus a panel icon that changes while it plays.
- 🔊 **Volume slider** that changes only this stream's volume, not your system volume.
- 💾 **Remembers** your last station and volume.
- 🖥️🖥️ **Works across monitors:** the applet on every screen shows the same stream, station and volume, and only one stream ever plays.
- 🔁 **Reconnects by itself** if the stream drops.
- 🧹 **No leftover audio:** if the applet crashes, the player stops too.
- 🪶 **Light:** a single ~20 MB binary that uses the GStreamer already on your system.

## 📡 Stations

| Station | Stream |
|---|---|
| Radio Nova | MP3 128k |
| Radio 1 Rock | MP3 128k |
| Radio 1 | MP3 128k |
| BG Radio | OGG 96k |
| Radio Energy | OGG 96k |
| Radio City | OGG 96k |
| Radio Veronika | OGG 96k |
| Avto Radio | AAC |
| Nova News | AAC |

The stream addresses and song data are the same ones the stations' own websites use.

## 📦 Install

Tested on **Pop!_OS 24.04 with COSMIC** (Wayland). It should work on any distro running the COSMIC desktop.

Pick **A** (one command, does everything) or **B** (build it yourself, then [add it to the panel](#add-it-to-the-panel)).

### A. One-line install (recommended)

For **x86_64 Pop!_OS / Ubuntu 24.04 or newer**:

```sh
curl -fsSL https://raw.githubusercontent.com/donjordano/CosmoBGRadiosPlayer/main/install.sh | bash
```

[`install.sh`](install.sh) downloads the latest release, checks its checksum, installs any missing
packages (it asks for your password only if something is missing), installs the applet to `~/.local/bin`,
adds it to your top panel and reloads the panel. Run it again any time to update.

Prefer to look before you run? `curl -fsSLO https://raw.githubusercontent.com/donjordano/CosmoBGRadiosPlayer/main/install.sh`, read it, then `bash install.sh`.
You can also grab the archive by hand from the [latest release](https://github.com/donjordano/CosmoBGRadiosPlayer/releases/latest).

### B. Build from source

#### 1. System packages

```sh
sudo apt install -y build-essential pkg-config libxkbcommon-dev libwayland-dev \
  gstreamer1.0-tools gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav pulseaudio-utils curl
```

`pulseaudio-utils` provides `pactl`, which sets the volume and works fine on PipeWire.
`gstreamer1.0-libav` decodes the AAC stations.

#### 2. Rust (1.93 or newer)

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # skip if you already have rustup
rustup update stable
```

#### 3. Build and install

```sh
git clone https://github.com/donjordano/CosmoBGRadiosPlayer.git
cd CosmoBGRadiosPlayer
cargo build --release

install -Dm755 target/release/cosmo-bg-radios-player ~/.local/bin/cosmo-bg-radios-player
sed "s|^Exec=.*|Exec=$HOME/.local/bin/cosmo-bg-radios-player|" \
  res/io.github.CosmoBGRadiosPlayer.desktop \
  > ~/.local/share/applications/io.github.CosmoBGRadiosPlayer.desktop
```

The `.desktop` file gets an absolute path because the panel doesn't always have `~/.local/bin` in its `PATH`.

### Add it to the panel

**Settings → Desktop → Panel → Applets → Add applet → BG Radios**

If it doesn't show up in the list, restart the panel with `pkill -x cosmic-panel` (it comes straight back).

## 🎧 Usage

| Action | How |
|---|---|
| Open the player | Click the 📻 icon in the panel |
| Play / stop | The round red button |
| Switch station | The dropdown at the top (switches straight away if playing) |
| What's playing | Hover the panel icon |
| Close the applet | **Quit** at the bottom of the popup |

> After **Quit**, COSMIC won't relaunch the applet on its own. Run `pkill -x cosmic-panel` or log out and back in to get it back.

Settings are kept in `~/.config/cosmo-bg-radios-player/` as two one-line files, `station` and `volume`.

## 🔄 Update

**Installed with the script:** just run the [one-line install](#a-one-line-install-recommended) again.

**From source:**

```sh
git pull && cargo build --release
install -m755 target/release/cosmo-bg-radios-player ~/.local/bin/
pkill -x cosmic-panel   # reload the panel so it picks up the new binary
```

## 🗑️ Uninstall

```sh
curl -fsSL https://raw.githubusercontent.com/donjordano/CosmoBGRadiosPlayer/main/install.sh | bash -s -- --uninstall
```

This removes the applet, its panel entry and its settings, and reloads the panel. System packages stay installed.

Or by hand: remove it from the panel in Settings, then:

```sh
rm ~/.local/bin/cosmo-bg-radios-player \
   ~/.local/share/applications/io.github.CosmoBGRadiosPlayer.desktop
rm -r ~/.config/cosmo-bg-radios-player
```

## 🛠️ How it works

```
 panel click ─► libcosmic popup ─► gst-launch-1.0 playbin ─► PipeWire / PulseAudio
                     │                       ▲
                     │                       └── pactl set-sink-input-volume
                     └── every 20 s ─► meta.metacast.eu (now playing) ─► curl (album cover)
```

- **Playback:** each stream runs in a `gst-launch-1.0 playbin` child process, so there are no GStreamer dev headers to install. A check every 3 seconds restarts it if it exits.
- **Volume:** the slider is applied to this one stream's PulseAudio/PipeWire volume. The starting volume is passed to `playbin` using the same curve, so the two always match.
- **Now playing:** the station's song data is fetched over plain HTTP (the HTTPS version has a broken certificate chain, and the stations' sites use HTTP too). Album covers are fetched with `curl`, and only `http(s)` addresses are accepted.
- **Multiple monitors:** the panel starts one applet process per monitor. They share one player through `player.pid` in the settings folder, which each copy checks once a second. Station and volume are shared through the same folder.
- **Everything lives in one file,** [`src/main.rs`](src/main.rs).

### Develop

```sh
cargo test             # parser and settings tests
cargo build --release  # then reinstall as shown in "Update"
```

### Add a station

Add one entry to the `STATIONS` array in `src/main.rs`:

```rust
Station { name: "My Station", slug: "metacast-id", url: "http://…", logo: include_bytes!("../res/logos/my.svg") },
```

To find a station's `url` and `slug`, open `https://www.<station>.bg/site/streamjs`: the `allStreams` list has the stream addresses, and `metaUrlSlug` is the slug.

## 🤝 Contributing

Issues and pull requests are welcome. Ideas:

- [ ] Media keys / MPRIS support
- [ ] Choose stream quality

## ⚖️ License

[GPL-3.0](LICENSE) © [donjordano](https://github.com/donjordano)

The station names, logos and streams belong to their owners. They're included only so you can recognize each station; this project is not affiliated with Radio Nova or its sister stations.
