{ pkgs, self }:

let
  inherit (pkgs.stdenv.hostPlatform) system;
in
{
  # Builds it and runs its tests.
  package = self.packages.${system}.smooth;

  # Signs in to the session in a virtual machine and uses it.
  session = pkgs.testers.runNixOSTest {
    name = "smooth-session";

    nodes.machine =
      { config, pkgs, ... }:
      {
        imports = [ self.nixosModules.smooth ];

        programs.smooth = {
          enable = true;
          settings.bar.pins = [ "foot" ];
          session.wallpaper = "${pkgs.runCommand "wallpaper.png" { nativeBuildInputs = [ pkgs.imagemagick ]; }
            ''
              magick -size 640x400 gradient:'#2b1f4d'-'#0d3b4a' $out
            ''
          }";
        };

        users.users.alice = {
          isNormalUser = true;
          uid = 1000;
        };
        services.greetd = {
          enable = true;
          settings = rec {
            initial_session = {
              user = "alice";
              # What a sign-in screen does with the session's file.
              command = "${pkgs.writeShellScript "sign-in" ''
                export XDG_CURRENT_DESKTOP=labwc:wlroots XDG_SESSION_TYPE=wayland WLR_RENDERER=pixman
                exec systemd-cat --identifier=session \
                  $(sed -n 's/^Exec=//p' ${config.services.displayManager.sessionData.desktops}/share/wayland-sessions/smooth.desktop)
              ''}";
            };
            default_session = initial_session;
          };
        };
        # A real sign-in screen waits for the graphics card. Here it has to be said.
        systemd.services.greetd = {
          wants = [ "systemd-udev-settle.service" ];
          after = [ "systemd-udev-settle.service" ];
        };
        services.pipewire = {
          enable = true;
          alsa.enable = true;
          pulse.enable = true;
        };

        virtualisation = {
          memorySize = 2048;
          qemu.options = [ "-vga none -device virtio-gpu-pci" ];
        };
      };

    testScript = ''
      user = "sudo -u alice XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus WAYLAND_DISPLAY=wayland-0 "

      machine.wait_for_unit("graphical.target")
      with subtest("The session starts the bar and what belongs to it"):
          for unit in ["smooth", "smooth-lock", "smooth-wallpaper", "smooth-polkit"]:
              machine.wait_until_succeeds(user + f"systemctl --user is-active {unit}.service")
          machine.wait_until_succeeds("test -S /run/user/1000/smooth-wayland-0.sock")
          machine.sleep(3)
          machine.screenshot("bar")

      with subtest("Its panels open"):
          for panel in ["start", "home", "quick", "power"]:
              machine.succeed(user + f"smooth msg {panel}")
              machine.sleep(2)
              machine.screenshot(panel)
          machine.succeed(user + "smooth msg close")

      with subtest("A program is started from Start"):
          machine.succeed(user + "smooth msg start")
          machine.sleep(2)
          machine.send_chars("foot\n", delay=0.2)
          machine.wait_until_succeeds("pgrep -u alice -x foot")
          machine.sleep(3)
          machine.screenshot("program")

      with subtest("The bar comes back after a crash and the program does not notice"):
          foot = machine.succeed("pgrep -u alice -x foot").strip()
          before = machine.succeed(user + "systemctl --user show -P MainPID smooth.service").strip()
          # Not SEGV: Rust catches the first one, and when it was sent from outside the program goes on.
          machine.succeed(f"kill -ABRT {before}")
          machine.wait_until_fails(f"kill -0 {before}")
          machine.wait_until_succeeds(user + "smooth msg close")
          after = machine.succeed(user + "systemctl --user show -P MainPID smooth.service").strip()
          assert after not in ["0", before], "the bar was not started again"
          assert foot in machine.succeed("pgrep -u alice -x foot").split(), "the program ended with the bar"

      with subtest("Nothing complained"):
          machine.fail(user + "systemctl --user --failed --quiet --no-legend | grep .")
    '';
  };
}
