# Ping

A lightweight, standalone Windows audio router designed as a clean, bloat-free replacement for **SteelSeries GG / Sonar**.

Ping gives you Sonar-style mixer channels (`MASTER`, `GAME`, `CHAT`, `MEDIA`, `MIC`, and custom `AUX` channels), drag-and-drop per-app routing, live peak meters, per-app sub-mixing, ChatMix balance, device fallback priority, and global hotkeys—with no background suite, accounts, overlays, or custom virtual audio driver required.

---

## Features

- **Per-App Channel Routing**: Drag and drop running audio apps from **Apps to be routed** onto `GAME`, `CHAT`, `MEDIA`, or custom `AUX` channels (or right-click to assign). All processes belonging to an executable (e.g., Chrome, Edge, Discord) are grouped and routed together.
- **Auto-Routing Engine**: A background thread reconciles Windows audio endpoints every 2 seconds, so newly launched apps automatically route to their saved channel and inherit your current fader, mute, and ChatMix levels—even when Ping is minimized to the system tray.
- **Live Peak Audio Meters**: Real-time, dB-scaled peak meters with smooth decay beside every channel fader and inside each channel tab. While the window is visible, the **MIC** channel also monitors your active input device.
- **Per-App Sub-Mix & Channel Tabs**: Open the `Game`, `Chat`, `Media`, `Mic`, or `Aux` tabs to adjust relative volume trim and mute state for each individual app inside that channel.
- **Device Fallback Priority**: Define an ordered primary + fallback device list per channel. If your headset disconnects, Ping automatically switches the channel and its apps to the next available device.
- **ChatMix**: A dedicated horizontal balance bar below the mixer with a center (`0`) tick, snap-to-center, and live Game/Chat percentage readouts.
- **System Tray & Start with Windows**: Optional close-to-tray behavior and autostart (`--minimized`) configurable from **Settings**.
- **Global Hotkeys**:
  | Shortcut | Action |
  | :--- | :--- |
  | `Ctrl + Alt + M` | Toggle microphone mute |
  | `Ctrl + Alt + Shift + M` | Toggle master mute |
  | `Ctrl + Alt + ,` | Shift ChatMix toward Game |
  | `Ctrl + Alt + .` | Shift ChatMix toward Chat |
- **Persistent Configuration**: Channel devices, fallback lists, fader levels, mute states, ChatMix balance, and app-to-channel assignments are saved to `%APPDATA%\AudioRouter\config.json`.

---

## Requirements

- **Windows 10 (21H2+) or Windows 11** (uses Windows Core Audio and the per-app `Windows.Media.Internal.AudioPolicyConfig` API)
- **Rust toolchain** (`cargo`, stable MSVC target)
- **Visual Studio 2022** (or Build Tools) with the **Desktop development with C++** workload and **Windows 10/11 SDK**

---

## Build

Clone the repository and run:

```powershell
cargo build --release
```

The compiled executable will be at:

```text
target\release\audio-router.exe
```

To run the unit tests:

```powershell
cargo test
```

---

## Run

```powershell
cargo run --release
```

### Command-Line Flags

| Flag | Description |
| :--- | :--- |
| `--minimized` | Start hidden in the system tray (used by *Start with Windows*) |
| `--screenshot <file.png>` | Render the UI once, save a window capture to `<file.png>`, and exit |

---

## How It Works

Ping uses native Windows APIs instead of installing virtual audio devices:

- **App routing**: `IAudioPolicyConfig21H2` (`SetPersistedDefaultAudioEndpoint` / `GetPersistedDefaultAudioEndpoint`) assigns each process's output endpoint directly in Windows.
- **Device enumeration & fallback**: `IMMDeviceEnumerator` lists active playback (`eRender`) and capture (`eCapture`) devices and tracks the system default.
- **Volume, mute & meters**: `ISimpleAudioVolume` controls per-app volume/mute (including ChatMix attenuation), `IAudioEndpointVolume` controls microphone level/mute, and `IAudioMeterInformation` provides live peak readings.

### Current Limitations

- Because Ping routes directly to physical Windows endpoints without a virtual audio driver, **parametric EQ, spatial audio, and AI mic noise cancellation (DSP)** are not currently included.

---

## Project Layout

```text
├── build.rs                 # Compiles native/audio_native.cpp against the Windows SDK
├── Cargo.toml
├── native/
│   └── audio_native.cpp     # C++17 Windows Core Audio & AudioPolicyConfig bridge
└── src/
    ├── main.rs              # Entry point, CLI flags, window setup
    ├── lib.rs
    ├── audio.rs             # Safe Rust FFI wrapper and MeterCache
    ├── model.rs             # Channels, app grouping, ChatMix math, JSON config
    ├── engine.rs            # Background auto-routing & meter polling thread
    ├── system.rs            # Tray icon, global hotkeys, Win32 autostart
    ├── app.rs               # eframe::App orchestration & layout
    └── ui/
        ├── header.rs        # Ping header, channel tabs, + aux button
        ├── channel_strip.rs # Vertical strip, fader, meter, mute, drop zone
        ├── channel_view.rs  # Per-app sub-mix & device fallback priority tab
        ├── chatmix.rs       # Full-width ChatMix balance bar
        ├── icons.rs         # Vector icons painted via egui::Painter
        └── theme.rs         # Dark palette and channel accent colors
```
