#!/usr/bin/env bash
# One-time server setup for the Ribbot Lichess bot (Ubuntu, x86-64 or ARM).
# Usage: git clone https://github.com/JavaSqr/ribbot.git ~/ribbot && bash ~/ribbot/deploy/setup.sh
set -euo pipefail

main() {
    RIBBOT="$HOME/ribbot"
    BOT="$HOME/lichess-bot"

    echo "== packages"
    sudo apt-get update -q
    sudo apt-get install -y -q git build-essential curl python3-venv python3-pip

    echo "== Rust"
    if ! [ -x "$HOME/.cargo/bin/cargo" ]; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    fi

    echo "== repositories"
    [ -d "$RIBBOT/.git" ] || git clone https://github.com/JavaSqr/ribbot.git "$RIBBOT"
    [ -d "$BOT/.git" ] || git clone https://github.com/lichess-bot-devs/lichess-bot.git "$BOT"
    mkdir -p "$BOT/engines"
    [ -d "$BOT/venv" ] || python3 -m venv "$BOT/venv"
    "$BOT/venv/bin/pip" install -q -r "$BOT/requirements.txt"

    echo "== Lichess token"
    if ! sudo test -s /etc/ribbot/bot.env; then
        read -rsp "Paste the bot's Lichess token (input is hidden): " token < /dev/tty
        echo
        sudo mkdir -p /etc/ribbot
        printf 'LICHESS_BOT_TOKEN=%s\n' "$token" | sudo tee /etc/ribbot/bot.env > /dev/null
        sudo chmod 600 /etc/ribbot/bot.env
        unset token
    fi

    echo "== build and test"
    chmod +x "$RIBBOT/deploy/update.sh"
    "$RIBBOT/deploy/update.sh" --force

    echo "== services"
    for unit in ribbot-bot.service ribbot-update.service ribbot-update.timer; do
        sed -e "s|@USER@|$USER|g" -e "s|@HOME@|$HOME|g" "$RIBBOT/deploy/$unit" \
            | sudo tee "/etc/systemd/system/$unit" > /dev/null
    done
    sudo systemctl daemon-reload
    sudo systemctl enable --now ribbot-bot.service ribbot-update.timer

    echo
    echo "Done. Bot log:     journalctl -u ribbot-bot -f"
    echo "      Update log:  journalctl -u ribbot-update"
}

main "$@"
