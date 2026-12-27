{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.smooth;
  toml = pkgs.formats.toml { };

  # Smooth passes over what it does not understand. Here a mistake is found before the system is switched to it.
  settingsFile =
    pkgs.runCommand "smooth-config.toml"
      { source = toml.generate "smooth-config-unchecked.toml" cfg.settings; }
      ''
        mkdir -p check/smooth
        cp $source check/smooth/config.toml
        HOME=$PWD XDG_CONFIG_HOME=$PWD/check ${lib.getExe cfg.package} --check
        cp $source $out
      '';

  terminal = lib.getExe cfg.session.terminal;

  screenshot = pkgs.writeShellApplication {
    name = "smooth-screenshot";
    runtimeInputs = with pkgs; [
      coreutils
      grim
      libnotify
      slurp
      wl-clipboard
      xdg-user-dirs
    ];
    text = ''
      area=()
      if [ "''${1-}" = area ]; then
        area=(-g "$(slurp)")
      fi
      dir="$(xdg-user-dir PICTURES)"
      file="$dir/screenshot-$(date +%F-%H%M%S).png"
      mkdir -p "$dir"
      grim "''${area[@]}" "$file"
      wl-copy --type image/png < "$file"
      notify-send --app-name=Smooth --icon="$file" --expire-time=3000 "$(basename "$file")" "$dir"
    '';
  };

  labwcConfig =
    pkgs.runCommand "smooth-labwc"
      {
        nativeBuildInputs = [ pkgs.libxml2 ];
        inherit (cfg.session) extraKeybinds;
      }
      ''
        cp -r ${./session} $out
        chmod -R u+w $out
        substituteInPlace $out/rc.xml $out/menu.xml \
          --replace-quiet '<!-- @extraKeybinds@ -->' "$extraKeybinds" \
          --replace-quiet @smooth@ ${lib.getExe cfg.package} \
          --replace-quiet @swaylock@ ${lib.getExe pkgs.swaylock} \
          --replace-quiet @screenshot@ ${lib.getExe screenshot} \
          --replace-quiet @terminal@ ${terminal}
        xmllint --noout $out/rc.xml $out/menu.xml
      '';

  xkb = config.services.xserver.xkb;
  start = pkgs.writeShellScript "smooth-session" ''
    # What the user or the system has set already wins.
    export XKB_DEFAULT_LAYOUT="''${XKB_DEFAULT_LAYOUT-${xkb.layout}}"
    export XKB_DEFAULT_VARIANT="''${XKB_DEFAULT_VARIANT-${xkb.variant}}"
    export XKB_DEFAULT_OPTIONS="''${XKB_DEFAULT_OPTIONS-${xkb.options}}"
    export XCURSOR_THEME="''${XCURSOR_THEME:-Adwaita}"
    export XCURSOR_SIZE="''${XCURSOR_SIZE:-24}"
    own="''${XDG_CONFIG_HOME:-$HOME/.config}/smooth/labwc"
    if [ -e "$own/rc.xml" ]; then
      config="$own"
    else
      config=${labwcConfig}
    fi
    status=0
    ${lib.getExe cfg.session.compositor} --config-dir "$config" || status=$?
    # labwc does this itself when it ends well. After a crash the services would wait for it, and get in the way
    # of the next session.
    systemctl --user stop graphical-session.target
    exit "$status"
  '';
  session =
    pkgs.runCommand "smooth-session"
      {
        # Tells NixOS the names of the sessions in here.
        passthru.providedSessions = [ "smooth" ];
      }
      ''
        install -Dm644 ${pkgs.writeText "smooth.desktop" ''
          [Desktop Entry]
          Name=Smooth
          Comment=A floating bar, a pill and windows, with little else running
          Exec=${start}
          Type=Application
          DesktopNames=labwc;wlroots
        ''} $out/share/wayland-sessions/smooth.desktop
      '';

  # Services of the session. They come and go with it and never run in GNOME or Plasma.
  part = {
    partOf = [ "graphical-session.target" ];
    after = [ "graphical-session.target" ];
    wantedBy = [ "smooth-session.target" ];
  };
in
{
  options.programs.smooth = {
    enable = lib.mkEnableOption "Smooth, a bar with a pill, Start and quick settings for Wayland";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalExpression "pkgs.callPackage ./package.nix { }";
      description = "The package to use.";
    };

    settings = lib.mkOption {
      inherit (toml) type;
      default = { };
      example = lib.literalExpression ''
        {
          bar.pins = [ "firefox" "org.gnome.Nautilus" "cockos-reaper" ];
          general.clock = "h24";
          look.accent = "#7c9cff";
        }
      '';
      description = ''
        What `/etc/xdg/smooth/config.toml` says. It counts for everybody who has not changed anything in Smooth
        yet. From then on the file `~/.config/smooth/config.toml` of that user counts as a whole.
      '';
    };

    iconTheme = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "Papirus-Dark";
      description = "Name of the icon theme. By default the one that GTK programs use.";
    };

    session = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Whether to offer a session named “Smooth” on the sign-in screen, made of the compositor labwc and
          Smooth. Other desktops stay as they are. Turn this off to start `smooth` from a compositor of your own.
        '';
      };

      compositor = lib.mkPackageOption pkgs "labwc" { };

      terminal = lib.mkPackageOption pkgs "foot" { };

      wallpaper = lib.mkOption {
        type = lib.types.nullOr (lib.types.either lib.types.path lib.types.str);
        default = null;
        example = "/run/current-system/sw/share/wallpapers/daw-os.png";
        description = "The picture behind the windows. Smooth takes its accent colour from it.";
      };

      extraKeybinds = lib.mkOption {
        type = lib.types.lines;
        default = "";
        example = ''<keybind key="W-r"><action name="Execute" command="reaper" /></keybind>'';
        description = "More keys, as in the `keyboard` section of labwc's `rc.xml`.";
      };
    };
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      {
        environment.systemPackages = [ cfg.package ];
        environment.etc."xdg/smooth/config.toml" = lib.mkIf (cfg.settings != { }) {
          source = settingsFile;
        };
        fonts.packages = [ pkgs.inter ];
      }

      (lib.mkIf cfg.session.enable {
        services.displayManager.sessionPackages = [ session ];
        services.graphical-desktop.enable = true;

        environment.systemPackages = [
          cfg.session.compositor
          cfg.session.terminal
          pkgs.adwaita-icon-theme
          pkgs.swaylock
          pkgs.wl-clipboard
          screenshot
        ]
        ++ lib.optional config.networking.networkmanager.enable pkgs.networkmanagerapplet;

        security.polkit.enable = true;
        # Without this swaylock would lock the screen and never open it again.
        security.pam.services.swaylock = { };
        programs.dconf.enable = lib.mkDefault true;
        programs.xwayland.enable = lib.mkDefault true;

        xdg.portal = {
          enable = true;
          wlr.enable = true;
          extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
          config.labwc.default = lib.mkDefault [
            "wlr"
            "gtk"
          ];
        };

        systemd.user.targets.smooth-session = {
          description = "Smooth session";
          bindsTo = [ "graphical-session.target" ];
          wants = [
            "graphical-session-pre.target"
            "xdg-desktop-autostart.target"
          ];
          after = [ "graphical-session-pre.target" ];
          before = [ "xdg-desktop-autostart.target" ];
        };

        systemd.user.services = {
          smooth = part // {
            description = "Smooth, the bar";
            # Programs that are started from the bar have to find what the user has installed.
            enableDefaultPath = false;
            environment = lib.filterAttrs (_: v: v != null) {
              SMOOTH_ICON_THEME = cfg.iconTheme;
              SMOOTH_WALLPAPER = if cfg.session.wallpaper == null then null else "${cfg.session.wallpaper}";
            };
            # A switch to a new system must not take the bar away in the middle of a recording.
            restartIfChanged = false;
            unitConfig.StartLimitIntervalSec = 0;
            serviceConfig = {
              ExecStart = lib.getExe cfg.package;
              Restart = "on-failure";
              RestartSec = 1;
              # What was started from the bar goes on without it.
              KillMode = "process";
              Slice = "session.slice";
            };
          };

          smooth-polkit = part // {
            description = "Asks for the password when a program needs more rights";
            serviceConfig = {
              ExecStart = "${pkgs.polkit_gnome}/libexec/polkit-gnome-authentication-agent-1";
              Restart = "on-failure";
              RestartSec = 1;
            };
          };

          # Only before sleep and when it is asked for. A screen that locks by itself disturbs a recording.
          smooth-lock = part // {
            description = "Locks the screen before the computer sleeps";
            path = [ pkgs.bash ];
            serviceConfig = {
              ExecStart = "${lib.getExe pkgs.swayidle} -w before-sleep '${lib.getExe pkgs.swaylock} -f' lock '${lib.getExe pkgs.swaylock} -f'";
              Restart = "on-failure";
              RestartSec = 1;
            };
          };

          smooth-wallpaper = lib.mkIf (cfg.session.wallpaper != null) (
            part
            // {
              description = "The picture behind the windows";
              serviceConfig = {
                ExecStart = "${lib.getExe pkgs.swaybg} -m fill -c 14121e -i ${lib.escapeShellArg "${cfg.session.wallpaper}"}";
                Restart = "on-failure";
                RestartSec = 1;
              };
            }
          );
        };
      })
    ]
  );
}
