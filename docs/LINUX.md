# Smooth on Linux and NixOS

The Windows version is drawn by the compositor of Windows and asks Windows for everything, so none of that part can run elsewhere.
The Linux version is a second, smaller program, [`crates/linux`](../crates/linux), on the same foundation: settings, search, sums,
"dentist tomorrow 3pm", timers, languages, colours and springs come from `core`, `shapes` and `motion`. It draws by itself and talks
to Wayland, D-Bus and PipeWire.

![Start, the home panel and quick settings](images/linux.webp)

## What it has

- **The bar**: disk, memory, processor, network speed, clock, battery, the pill, pinned and open apps, the tray, "show desktop". On
  every screen, at the bottom or at the top.
- **The pill**: music, timer, next event, notifications, volume and brightness.
- **Home**: player, timer and focus, to-dos, notifications, a week with your own events.
- **Start**: all apps, sums, `timer 10`, shortcuts such as `yt lo-fi`, addresses, the web.
- **Quick settings**: network, volume, output, microphone, quiet, dark, brightness, and the **audio buffer** of PipeWire, from 64 to 1024
  samples with the delay in milliseconds. "Auto" leaves the choice to the programs.

Not there yet: weather, AI limits, GitHub, screen time, clipboard list, file search, volume of each app, Wi-Fi list (a click opens the
network editor), window previews, dragging islands, hiding by itself, a settings window, updates by itself (Nix does that). Covers of
music are shown when they are files on this computer; they are never fetched.

## What it needs

A Wayland compositor with `wlr-layer-shell`. **GNOME does not have it**, so the bar cannot appear inside a GNOME session. That is
why the NixOS module brings a session of its own, made of [labwc](https://labwc.github.io) and Smooth. GNOME or Plasma stay
installed and can be chosen on the sign-in screen as before.

| Compositor | |
|---|---|
| labwc | what the "Smooth" session uses, and what it was tested with |
| Sway, Hyprland, niri, river, Wayfire | have what is needed; not tried |
| KDE Plasma | shows the bar, but does not tell which windows are open; not tried |
| GNOME | not possible |

## NixOS

Add the flake and switch the module on:

```nix
{
  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.xz";
  inputs.smooth.url = "github:SannyGrooves/smooth-linux-";
  inputs.smooth.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { nixpkgs, smooth, ... }: {
    nixosConfigurations.studio = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        smooth.nixosModules.default
        { programs.smooth.enable = true; }
      ];
    };
  };
}
```

After `nixos-rebuild switch`, sign out and choose **Smooth** on the sign-in screen (in GDM behind the cogwheel).

| Option | |
|---|---|
| `programs.smooth.enable` | installs Smooth |
| `programs.smooth.settings` | the settings, as in `config.toml`; a wrong value stops the build |
| `programs.smooth.iconTheme` | icon theme; by default the one of GTK |
| `programs.smooth.session.enable` | the "Smooth" session, on unless you turn it off |
| `programs.smooth.session.wallpaper` | picture behind the windows; the accent colour comes from it |
| `programs.smooth.session.terminal` | the terminal behind <kbd>Win</kbd>+<kbd>Enter</kbd>, `foot` by default |
| `programs.smooth.session.compositor` | the labwc package |
| `programs.smooth.session.extraKeybinds` | more keys, as in labwc's `rc.xml` |

Without the module, `nix run github:SannyGrooves/smooth-linux- -- --try` starts the bar in a session that is running, and takes neither
the notifications nor the tray.

### DAW-OS

In `nixdaw/flake.nix`, next to the other inputs:

```nix
inputs.smooth.url = "github:SannyGrooves/smooth-linux-";
inputs.smooth.inputs.nixpkgs.follows = "nixpkgs";
```

A new file `nixdaw/modules/smooth.nix`, and `./smooth.nix` in the list in `modules/default.nix`:

```nix
{ config, flakeSelf, ... }:
{
  imports = [ flakeSelf.inputs.smooth.nixosModules.default ];

  programs.smooth = {
    enable = true;
    iconTheme = config.daw.iconTheme;
    settings.bar.pins = config.daw.taskbarPins;
    session.wallpaper = "/run/current-system/sw/share/wallpapers/daw-os.png";
  };
}
```

## Keys in the session

| | |
|---|---|
| <kbd>Win</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>H</kbd> / <kbd>N</kbd> / <kbd>A</kbd> | home, notifications, quick settings |
| <kbd>Win</kbd>+<kbd>Enter</kbd>, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd> | terminal, also without the bar |
| <kbd>Win</kbd>+<kbd>E</kbd> / <kbd>L</kbd> / <kbd>D</kbd> | files, lock, show desktop |
| <kbd>Win</kbd>+arrows | half of the screen, maximise, minimise |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> / <kbd>F4</kbd> | change window, close it |
| <kbd>Print</kbd>, <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> | picture of the screen, or of a part of it; saved and copied |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Del</kbd> | lock, sleep, sign out, restart, shut down |

Keys for volume, music and brightness work as printed on them. On other compositors bind `smooth msg <command>`; `smooth --help` has the list.
To change labwc itself, copy the folder that `ps` shows behind `labwc --config-dir` to `~/.config/smooth/labwc`.

## Made for recording

- Each program that is started from the bar gets a scope of its own from systemd. If Smooth crashes or is restarted, the DAW does not
  notice, and the bar is back after a second.
- A `nixos-rebuild switch` does not restart the bar. The new version comes with the next sign-in.
- Nothing is drawn while nothing changes. With all islands on, an idle bar wakes up every two seconds for the readings.
- The screen never locks or turns off by itself; it locks before the computer sleeps.
- Smooth has no raised priority, because programs started from it would inherit that and get in the way of the audio threads.

## Files

| | |
|---|---|
| `~/.config/smooth/config.toml` | your settings, in the same form as on Windows; written when you change something |
| `/etc/xdg/smooth/config.toml` | the settings from NixOS; they count as long as you have none of your own |
| `~/.local/share/smooth/` | to-dos, events, the timer |

`smooth --check` reads the settings and says what is wrong. `systemctl --user status smooth` and `journalctl --user -u smooth` tell what happened.

## Working on it

```
nix develop                                          the compiler and libraries
cargo run -p smooth-linux -- --try                   next to what is running
cargo run -p smooth-linux -- --render home out.png   a view as a picture, without a compositor
cargo test -p smooth-linux
nix flake check                                      builds the package and signs in to the session in a virtual machine
```

The crate depends on nothing from Windows, and is an almost empty program there, so that the workspace builds on both.
`app.rs` has the surfaces and the loop, `acts.rs` what a click does, `views.rs` what is drawn, `bus.rs` D-Bus, `sound.rs` PipeWire.

New dependencies, and why: `smithay-client-toolkit` for Wayland, `cosmic-text` for words in every script, `resvg` for shapes and SVG
icons, `image` for other icons and covers, `zbus` for D-Bus, `libc` for the local time and the disks.
