#!/usr/bin/env bash
# Installs hermes-beaver on the host. Run as root; idempotent.
#   DEPLOY_USER=<desktop user> [DEPLOY_KIOSK=yes|no] install.sh <staging dir>
# The staging dir holds the binary, this script's companions and, optionally,
# config.toml and sway-host.conf (from the repo's gitignored secrets/).
# DEPLOY_KIOSK=no installs the web view only: nothing on the host's monitor, and a kiosk
# installed earlier is stopped and disabled. Default: yes.
set -euo pipefail

STAGE=${1:?usage: DEPLOY_USER=<user> install.sh <staging dir>}
USER_NAME=${DEPLOY_USER:?set DEPLOY_USER}
WITH_KIOSK=${DEPLOY_KIOSK:-yes}
case $WITH_KIOSK in
    yes | no) ;;
    *) echo "DEPLOY_KIOSK must be yes or no, not \"$WITH_KIOSK\"" >&2; exit 1 ;;
esac
[ "$(id -u)" -eq 0 ] || { echo "install.sh must run as root" >&2; exit 1; }

USER_UID=$(id -u "$USER_NAME")
USER_HOME=$(getent passwd "$USER_NAME" | cut -d: -f6)
RUNTIME=/run/user/$USER_UID
KIOSK=hermes-beaver-kiosk.service
step() { printf '\033[1m==> %s\033[0m\n' "$*"; }
as_user() { runuser -u "$USER_NAME" -- env -C "$USER_HOME" XDG_RUNTIME_DIR="$RUNTIME" DBUS_SESSION_BUS_ADDRESS="unix:path=$RUNTIME/bus" "$@"; }
# install -D would create missing directories as root: make them as the user first.
user_install() { as_user mkdir -p "$(dirname "${*: -1}")"; install -o "$USER_NAME" -g "$USER_NAME" "$@"; }
# Checksum of the files the kiosk session runs on, to restart sway only when they change.
kiosk_sum() { { cat /etc/systemd/system/$KIOSK /etc/pam.d/hermes-beaver-kiosk \
    "$USER_HOME/.config/hermes-beaver/sway.conf" "$USER_HOME"/.config/hermes-beaver/sway.d/*.conf \
    2>/dev/null || true; } | sha256sum; }

if [ "$WITH_KIOSK" = yes ]; then
    step "System packages: ddcutil (brightness over DDC/CI), sway (Wayland compositor, also monitor standby), kbd (chvt)"
    PKGS=()
    command -v ddcutil >/dev/null || PKGS+=(ddcutil)
    command -v sway >/dev/null || PKGS+=(sway)
    command -v chvt >/dev/null || PKGS+=(kbd)
    # No recommends: they bring Xwayland, swaybg, swayidle, swaylock and a terminal.
    if [ ${#PKGS[@]} -eq 0 ]; then echo "already installed"
    else DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "${PKGS[@]}"; fi

    step "i2c access for $USER_NAME"
    groupadd -f i2c
    if id -nG "$USER_NAME" | tr ' ' '\n' | grep -qx i2c; then echo "already in group i2c"
    else usermod -aG i2c "$USER_NAME"; echo "added to group i2c (applies from the next login; the seat ACL covers the current one)"; fi
    udevadm control --reload-rules && udevadm trigger --subsystem-match=i2c-dev || true
fi

step "Binary -> $USER_HOME/.local/bin/hermes-beaver"
user_install -m 755 "$STAGE/hermes-beaver" "$USER_HOME/.local/bin/.hermes-beaver.new"
mv -f "$USER_HOME/.local/bin/.hermes-beaver.new" "$USER_HOME/.local/bin/hermes-beaver"
"$USER_HOME/.local/bin/hermes-beaver" --version

step "Config"
# Directories an older install.sh created as root (install -D).
find "$USER_HOME/.config/hermes-beaver" "$USER_HOME/.config/autostart" -type d -user root \
    -exec chown "$USER_NAME:$USER_NAME" {} + 2>/dev/null || true
CONFIG=$USER_HOME/.config/hermes-beaver/config.toml
if [ -f "$STAGE/config.toml" ]; then
    user_install -m 644 "$STAGE/config.toml" "$CONFIG"; echo "installed from secrets/config.toml"
elif [ ! -f "$CONFIG" ]; then
    printf '# hermes-beaver config; every key is optional. See PLAN.md.\n' > "$STAGE/default.toml"
    user_install -m 644 "$STAGE/default.toml" "$CONFIG"; echo "wrote an empty default"
else echo "kept existing $CONFIG"; fi

step "Avatars -> $USER_HOME/.config/hermes-beaver/avatars (from secrets/avatars)"
if [ -d "$STAGE/avatars" ]; then
    for f in "$STAGE"/avatars/*; do
        [ -f "$f" ] && user_install -m 644 "$f" "$USER_HOME/.config/hermes-beaver/avatars/$(basename "$f")" && echo "installed $(basename "$f")"
    done
else echo "none"; fi

step "systemd user units and sway config"
user_install -m 644 "$STAGE/hermes-beaver-web.service" "$USER_HOME/.config/systemd/user/hermes-beaver-web.service"
# The XFCE autostart entry from the X11 days.
rm -fv "$USER_HOME/.config/autostart/hermes-beaver.desktop"

if [ "$WITH_KIOSK" = yes ]; then
    BEFORE=$(kiosk_sum)
    user_install -m 644 "$STAGE/hermes-beaver.service" "$USER_HOME/.config/systemd/user/hermes-beaver.service"
    user_install -m 644 "$STAGE/sway.conf" "$USER_HOME/.config/hermes-beaver/sway.conf"
    if [ -f "$STAGE/sway-host.conf" ]; then
        user_install -m 644 "$STAGE/sway-host.conf" "$USER_HOME/.config/hermes-beaver/sway.d/host.conf"
        echo "host settings from secrets/sway.conf"
    fi
    # Sway brings up a backend even to validate: the headless one needs no seat or GPU.
    if ! as_user env WLR_BACKENDS=headless WLR_RENDERER=pixman \
        sway --validate --config "$USER_HOME/.config/hermes-beaver/sway.conf"; then
        echo "sway rejects the config: the session stays as it is" >&2; exit 1
    fi

    step "Kiosk session: sway on tty7, no display manager, no X server"
    install -m 644 "$STAGE/hermes-beaver-kiosk.pam" /etc/pam.d/hermes-beaver-kiosk
    sed -e "s|@USER@|$USER_NAME|g" -e "s|@HOME@|$USER_HOME|g" "$STAGE/$KIOSK" > "$STAGE/kiosk.unit"
    install -m 644 "$STAGE/kiosk.unit" /etc/systemd/system/$KIOSK
    systemctl daemon-reload
    # The display manager it replaces (LightDM and its Xorg): stopped, and masked so that
    # package upgrades don't bring it back.
    DM=$(basename "$(readlink /etc/systemd/system/display-manager.service 2>/dev/null)" 2>/dev/null || true)
    if [ -n "$DM" ] && [ "$DM" != "$KIOSK" ]; then
        systemctl disable "$DM"
        systemctl stop "$DM" || true
        systemctl mask "$DM"
        echo "replaced $DM"
    fi
    systemctl enable $KIOSK
else
    step "No kiosk (DEPLOY_KIOSK=no): nothing on this host's monitor"
    # Sway first: the dashboard it started restarts by itself (Restart=always) until
    # sway is gone. Disabling also drops the display-manager alias, so it stays off at boot.
    if systemctl is-enabled -q $KIOSK 2>/dev/null || systemctl is-active -q $KIOSK; then
        systemctl disable --now $KIOSK
        echo "stopped and disabled $KIOSK (its files stay; DEPLOY_KIOSK=yes turns it back on)"
    else
        echo "no kiosk enabled or running"
    fi
    as_user systemctl --user stop hermes-beaver.service 2>/dev/null || true
    as_user systemctl --user reset-failed hermes-beaver.service 2>/dev/null || true
fi
# What the X session exported into the user manager; new services mustn't inherit it.
as_user systemctl --user unset-environment DISPLAY XAUTHORITY XAUTHLOCALHOSTNAME \
    DESKTOP_SESSION XDG_MENU_PREFIX XDG_SEAT_PATH XDG_SESSION_PATH XDG_CONFIG_DIRS \
    XDG_DATA_DIRS QT_ACCESSIBILITY 2>/dev/null || true
as_user systemctl --user daemon-reload

step "Web view: starts with the user manager (lingering: at boot), independent of sway"
# [web] token_file: generated once when missing, readable by the user (the web view
# runs as them) and root only. An existing file or directory is left as it is.
TOKEN_FILE=$(sed -n 's/^token_file *= *"\([^"]*\)".*/\1/p' "$CONFIG" | tail -1)
case $TOKEN_FILE in "~/"*) TOKEN_FILE=$USER_HOME/${TOKEN_FILE#"~/"} ;; esac
if [ -n "$TOKEN_FILE" ]; then
    if [ ! -e "$TOKEN_FILE" ]; then
        TOKEN_DIR=$(dirname "$TOKEN_FILE")
        if [ ! -d "$TOKEN_DIR" ]; then
            case $TOKEN_DIR in
                "$USER_HOME"/*) as_user mkdir -p "$TOKEN_DIR" ;;
                *) install -d -m 755 "$TOKEN_DIR" ;;
            esac
        fi
        (umask 077 && od -An -vtx1 -N32 /dev/urandom | tr -d ' \n' > "$STAGE/web.token" && echo >> "$STAGE/web.token")
        install -m 640 -o root -g "$USER_NAME" "$STAGE/web.token" "$TOKEN_FILE"
        rm -f "$STAGE/web.token"
        echo "generated a token in $TOKEN_FILE; the desktop app asks for it once (sudo cat $TOKEN_FILE)"
    else
        echo "token in $TOKEN_FILE"
    fi
    as_user test -r "$TOKEN_FILE" || echo "warning: $USER_NAME can't read $TOKEN_FILE, so the web view won't start" >&2
else
    echo "no [web] token_file: no token"
fi
loginctl enable-linger "$USER_NAME"
as_user systemctl --user enable hermes-beaver-web.service
as_user systemctl --user restart hermes-beaver-web.service
LISTEN=$(sed -n 's/^listen *= *"\([^"]*\)".*/\1/p' "$CONFIG" | tail -1)
echo "listening on http://${LISTEN:-127.0.0.1:8788 (the default: this machine only; set [web] listen)}/"

if [ "$WITH_KIOSK" = yes ]; then
    step "(Re)start the kiosk and the dashboard"
    if ! systemctl is-active -q $KIOSK; then
        systemctl start $KIOSK; echo "started sway (it starts the dashboard)"
    elif [ "$BEFORE" != "$(kiosk_sum)" ]; then
        systemctl restart $KIOSK; echo "restarted sway on the new config (it restarts the dashboard)"
    else
        as_user systemctl --user restart hermes-beaver.service; echo "restarted the dashboard"
    fi
fi
sleep 3
if [ "$WITH_KIOSK" = yes ]; then
    systemctl --no-pager --lines=0 status $KIOSK || true
    as_user systemctl --user --no-pager --lines=5 status hermes-beaver.service || true
fi
as_user systemctl --user --no-pager --lines=3 status hermes-beaver-web.service || true

step "Stop an MCP server left by an older release (there is none any more: the gate scripts report with call)"
if pkill -u "$USER_NAME" -f 'hermes-beaver mcp'; then echo "stopped it: remove the beaver entry from Hermes's mcp_servers"; else echo "none running"; fi

step "Done"
