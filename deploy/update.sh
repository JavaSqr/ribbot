#!/usr/bin/env bash
# Pulls new commits of Ribbot and lichess-bot, rebuilds, tests and restarts the bot.
# Run by ribbot-update.timer every 5 minutes. "update.sh --force" rebuilds anyway.
set -euo pipefail

# Everything sits in main(), so bash has read the whole file before git replaces it.
main() {
    RIBBOT="$HOME/ribbot"
    BOT="$HOME/lichess-bot"
    DEPLOYED="$HOME/.ribbot-deployed"
    export PATH="$HOME/.cargo/bin:$PATH"

    restart=0

    # Ribbot: compare the remote commit with the last commit that passed the tests.
    git -C "$RIBBOT" fetch -q origin main
    remote=$(git -C "$RIBBOT" rev-parse origin/main)
    if [ "${1:-}" = "--force" ] || [ "$remote" != "$(cat "$DEPLOYED" 2>/dev/null)" ]; then
        echo "ribbot: deploying $remote"
        git -C "$RIBBOT" reset -q --hard "$remote"
        cd "$RIBBOT"
        cargo build --release
        cargo test --release
        install -m 755 target/release/ribbot "$BOT/engines/ribbot.new"
        mv -f "$BOT/engines/ribbot.new" "$BOT/engines/ribbot"
        cp deploy/lichess-config.yml "$BOT/config.yml"
        echo "$remote" > "$DEPLOYED"
        restart=1
    fi

    # lichess-bot: follow upstream, so it keeps working when the Lichess API changes.
    git -C "$BOT" fetch -q origin
    if [ "$(git -C "$BOT" rev-parse HEAD)" != "$(git -C "$BOT" rev-parse '@{u}')" ]; then
        echo "lichess-bot: updating"
        git -C "$BOT" merge -q --ff-only '@{u}'
        "$BOT/venv/bin/pip" install -q -r "$BOT/requirements.txt"
        restart=1
    fi

    if [ "$restart" = 1 ]; then
        # The bot gets SIGINT and finishes its current game before it stops.
        sudo systemctl restart --no-block ribbot-bot
        echo "bot restart requested"
    fi
}

main "$@"
