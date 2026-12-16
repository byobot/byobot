# Run your own server

A byobot server keeps a logbook for each person who uses it. The iPhone app syncs with it, and agents connect to it from anywhere, each signed in to one person's account. Running one is free, and it's the same `byobot` program: `byobot host` serves every named profile in its home as an account.

This guide sets up `byobot host` on a Linux server with systemd, behind Caddy for HTTPS, with each person's account, WHOOP imports and hourly encrypted backups. It takes a server you can reach over SSH, a domain name whose A (and AAAA) record points at it, and ports 80 and 443 open. The commands are for Ubuntu; `byobot.example.com` stands for your domain.

## Secure the server

Sign in with an SSH key, then turn off password sign-in, so only your key gets in:

```bash
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin prohibit-password\n' | sudo tee /etc/ssh/sshd_config.d/10-byobot.conf
sudo sshd -t && sudo systemctl restart ssh
```

Sign in again from a second window before you close the first. Then allow only SSH, HTTP and HTTPS through the firewall (or the same three ports in your provider's firewall), and bring the server up to date:

```bash
sudo ufw allow OpenSSH && sudo ufw allow 80,443/tcp && sudo ufw --force enable
sudo apt update && sudo apt full-upgrade -y && sudo reboot
```

Ubuntu installs security updates every day after that.

## Install

Install what the build and the server need, then Rust:

```bash
sudo apt update && sudo apt install -y build-essential git caddy restic curl jq
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Build byobot and put it where the services find it:

```bash
git clone https://github.com/byobot/byobot.git && cd byobot
cargo build --release --locked -p byobot
sudo install -m 0755 target/release/byobot /usr/local/bin/byobot
```

## Serve

Make the user byobot runs as, and copy in the service files from `deploy/`:

```bash
sudo useradd --system --home-dir /var/lib/byobot --shell /usr/sbin/nologin byobot
sudo install -d -m 0755 /etc/byobot
sudo install -m 0600 deploy/host.env /etc/byobot/host.env
sudo install -m 0644 deploy/*.service deploy/*.timer /etc/systemd/system/
sudo install -m 0644 deploy/Caddyfile /etc/caddy/Caddyfile
```

Put your domain in place of `byobot.example.com` in `/etc/byobot/host.env` (`sudoedit` it, as it will hold a secret) and `/etc/caddy/Caddyfile`, then start both:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now byobot
sudo systemctl restart caddy
```

Caddy gets a certificate the first time someone opens `https://byobot.example.com`. The server keeps everything in `/var/lib/byobot` and logs to the journal: `journalctl -u byobot`.

Every command below runs as the byobot user on that home, so give it a short name for this shell:

```bash
alias byobot-server='sudo -u byobot BYOBOT_HOME=/var/lib/byobot byobot'
```

## Accounts

Make your own account first:

```bash
byobot-server --profile alex account invite
```

Open the link it prints and set your password, then make the account the server's admin:

```bash
byobot-server --profile alex account admin
```

If you tried byobot on your computer first, you can bring that logbook into your account now, before you sign in from the app. On your computer, run `byobot export byobot-export.jsonl` and copy the file to the server. Then restore it into your account and delete the copies, since the file holds your whole logbook and the key that protects it:

```bash
sudo install -o byobot -m 0600 byobot-export.jsonl /var/lib/byobot/byobot-export.jsonl
byobot-server --profile alex restore /var/lib/byobot/byobot-export.jsonl
sudo rm /var/lib/byobot/byobot-export.jsonl byobot-export.jsonl
```

Sign in from the iPhone app with `https://byobot.example.com`. From then on, Invite someone in the app's Settings makes an account for each person and gives you the link to send them. They set their password there, sign in from the app the same way, and add `https://byobot.example.com/mcp` to their assistant as a connector. `byobot-server account list` shows every account. `byobot-server --profile alex account remove` deletes one and its logbook, with the server stopped.

## WHOOP

Make an app in [WHOOP's developer dashboard](https://developer.whoop.com/docs/developing/getting-started) with the redirect URL `https://byobot.example.com/whoop/callback` and the recovery, cycles, sleep and workout scopes. Put its client id and secret in `/etc/byobot/host.env`, then restart the server:

```bash
sudoedit /etc/byobot/host.env
sudo systemctl restart byobot
```

Each person then connects their own WHOOP with Connect WHOOP in the app's Settings, or from a link their assistant gets with `connect_whoop`. The server imports WHOOP for every connected account each hour.

## Backups

`byobot backup DIR` copies every account's logbook and the server's accounts into a new folder, safely while the server runs. The backup service does that every hour and sends the copy to [restic](https://restic.net), encrypted, keeping hourly copies for two days and daily copies for a month. Sign-ins to services such as WHOOP aren't copied.

Make a bucket at a storage provider restic supports (the example is Backblaze B2's S3 address) and a key for that bucket alone, then fill in the secrets, readable by root only:

```bash
sudo install -m 0600 deploy/backup.env /etc/byobot/backup.env
sudoedit /etc/byobot/backup.env
```

`RESTIC_PASSWORD` encrypts every backup: keep it somewhere other than the server, as nothing can be restored without it. `BYOBOT_CHECK_URL` is optional, a check such as [Healthchecks.io](https://healthchecks.io) that emails you when backups stop. Give restic a short name that runs it with those secrets, make the repository, and start the timer:

```bash
alias byobot-restic='</dev/null sudo systemd-run --pipe --wait --quiet -p User=byobot -p EnvironmentFile=/etc/byobot/backup.env -p StateDirectory=byobot-restore -p CacheDirectory=byobot-backup -E RESTIC_CACHE_DIR=/var/cache/byobot-backup/restic restic'
byobot-restic init
sudo systemctl enable --now byobot-backup.timer
sudo systemctl start byobot-backup && byobot-restic snapshots
```

To restore, stop the server, put the newest copy in place of the home, and start it again:

```bash
sudo systemctl stop byobot
byobot-restic restore latest --target /var/lib/byobot-restore
sudo mv /var/lib/byobot /var/lib/byobot-before-restore
sudo mv /var/lib/byobot-restore/var/cache/byobot-backup/copy /var/lib/byobot
sudo systemctl start byobot
```

Then have each person connect WHOOP again, and remove `/var/lib/byobot-before-restore` and `/var/lib/byobot-restore` once all is well. Try a restore once before you rely on the backups.

## Shell

`deploy/shell.bash` colors the server's prompt and greets you at sign-in with the turtle and the server's status: whether byobot is running, when it was last updated, how the last backup went and how much disk is free. To use it, and turn off Ubuntu's own sign-in messages (the last sign-in among them):

```bash
sudo install -m 0644 deploy/shell.bash /etc/byobot/shell.bash
echo '. /etc/byobot/shell.bash' >> ~/.bashrc
touch ~/.hushlogin
```

## Update

The server can keep itself up to date. Every 15 minutes it looks at byobot's main branch. Once the Rust tests have passed on a new commit, it builds it, swaps it in and restarts. If the server doesn't come back within a minute, it puts the previous version back and skips that commit. Builds run as their own user at the lowest priority, and the first one takes a while because it installs Rust for that user. To turn it on:

```bash
sudo install -m 0755 deploy/byobot-update /usr/local/bin/byobot-update
sudo systemctl enable --now byobot-update.timer
```

`journalctl -u byobot-update` shows what it did. It updates the byobot program only, so when the files in `deploy/` change, copy them in again. To follow another branch or your own fork, set `BYOBOT_UPDATE_BRANCH` or `BYOBOT_UPDATE_REPO` with `sudo systemctl edit byobot-update`.

To update by hand instead:

```bash
cd byobot && git pull
cargo build --release --locked -p byobot
sudo install -m 0755 target/release/byobot /usr/local/bin/byobot
sudo systemctl restart byobot
```
