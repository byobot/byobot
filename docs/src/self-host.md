# Run your own server

A byobot server keeps a logbook for each person who uses it. The iPhone app syncs with it. Agents connect to it from anywhere, each signed in to one person's account. It's the same free `byobot` program. `byobot host` serves each named profile in its home as an account.

This guide sets up `byobot host` on a Linux server with systemd behind Caddy for HTTPS. It covers accounts, WHOOP imports and hourly encrypted backups. You need a server you can reach over SSH and a domain name whose A (and AAAA) record points at it. Ports 80 and 443 must be open. The commands are for Ubuntu. `byobot.example.com` stands for your domain.

## Secure the server

Sign in with an SSH key. Then turn off password sign-in so only your key works:

```bash
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin prohibit-password\n' | sudo tee /etc/ssh/sshd_config.d/10-byobot.conf
sudo sshd -t && sudo systemctl restart ssh
```

Check that you can still sign in from a second window before you close the first. Then allow only SSH, HTTP and HTTPS through the firewall (or open the same three ports in your provider's firewall) and update the server:

```bash
sudo ufw allow OpenSSH && sudo ufw allow 80,443/tcp && sudo ufw --force enable
sudo apt update && sudo apt full-upgrade -y && sudo reboot
```

After that Ubuntu installs security updates every day.

## Install

Install what the build and the server need and get the files in `deploy/`:

```bash
sudo apt update && sudo apt install -y build-essential rustup git caddy restic curl
git clone https://github.com/byobot/byobot.git && cd byobot
```

Create the user byobot runs as and the user that builds it. Then copy the files in:

```bash
sudo useradd --system --home-dir /var/lib/byobot --shell /usr/sbin/nologin byobot
sudo useradd --system --home-dir /var/lib/byobot-update --shell /usr/sbin/nologin byobot-update
sudo install -d -m 0755 /etc/byobot
sudo install -m 0600 deploy/host.env /etc/byobot/host.env
sudo install -m 0644 deploy/signers /etc/byobot/signers
sudo install -m 0644 deploy/*.service deploy/*.timer /etc/systemd/system/
sudo install -m 0644 deploy/Caddyfile /etc/caddy/Caddyfile
sudo install -m 0755 deploy/byobot-update /usr/local/bin/byobot-update
sudo systemctl daemon-reload
```

`/etc/byobot/signers` holds the keys whose releases your server installs. The one in `deploy/signers` belongs to byobot's maintainer. To trust only yourself see [Sign your own releases](#sign-your-own-releases).

Build and install the newest signed release. It takes a few minutes:

```bash
sudo systemctl start byobot-update
```

## Serve

Replace `byobot.example.com` with your domain in `/etc/byobot/host.env` and in `/etc/caddy/Caddyfile`. Edit `host.env` with `sudoedit` because it will hold a secret. Then start both:

```bash
sudo systemctl enable --now byobot
sudo systemctl restart caddy
```

Caddy gets a certificate the first time someone opens `https://byobot.example.com`. The server keeps everything in `/var/lib/byobot` and logs to the journal: `journalctl -u byobot`. The log shows wrong sign-in keys and each app someone approves.

The commands below run as the byobot user on that home. Give that a short name for this shell:

```bash
alias byobot-server='sudo -u byobot BYOBOT_HOME=/var/lib/byobot byobot'
```

## Accounts

Make an invite for yourself first:

```bash
byobot-server account invite
```

It prints a link that works once and for a week. Open it on your iPhone and tap **I have the app**. The app asks for a username and shows your sign-in key. Save the key in your password manager because nobody can get it back for you. Someone without an iPhone joins on the page.

If you tried byobot on your computer first, you can bring that logbook. On your computer run `byobot export byobot-export.jsonl` and copy the file to the server. The file holds your whole logbook and the key that protects it. Restore it and then delete both copies:

```bash
sudo install -o byobot -m 0600 byobot-export.jsonl /var/lib/byobot/byobot-export.jsonl
byobot-server --profile alex restore /var/lib/byobot/byobot-export.jsonl
sudo rm /var/lib/byobot/byobot-export.jsonl byobot-export.jsonl
```

Then make the invite with `byobot-server --profile alex account invite`. It comes with that username and logbook.

A logbook is locked once its person joins. It opens only for you and the apps you let in, so commands such as `byobot-server --profile alex list` stop working.

Make the account the server's admin:

```bash
byobot-server --profile alex account admin
```

Now you can use **Invite someone** in the app's Settings. It sends a link and the person who opens it picks their own username. It also shows the invites nobody used yet and you can cancel those. `byobot-server account list` shows them too. Everyone adds `https://byobot.example.com/mcp` to their agent as a connector. **Rename server** on the app's Account page or `byobot-server server name "Example home"` gives the server a name. The app then shows everyone the name in place of the address. You can't open their logbook and you can't make them a new key. Someone who loses their key makes a new one with **New sign-in key** in the app's Settings on a phone that's still signed in. `byobot-server --profile alex account remove` deletes one and its logbook. Stop the server first.

A logbook on a server can grow to 1 GiB. A year of data is about 30 MB. A full one can still be read. Phones keep new entries to themselves after that.

## WHOOP

Make an app in [WHOOP's developer dashboard](https://developer.whoop.com/docs/developing/getting-started) with the redirect URL `https://byobot.example.com/whoop/callback` and the recovery, cycles, sleep and workout scopes. Put its client id and secret in `/etc/byobot/host.env` and restart the server:

```bash
sudoedit /etc/byobot/host.env
sudo systemctl restart byobot
```

Each person then connects their own WHOOP with Connect WHOOP in the app's Settings or with a link their agent gets from `connect_whoop`. The server can open a logbook only while its person or one of their apps is connected. It imports from WHOOP then and at most once an hour. An account keeps one WHOOP. To change it disconnect the first in the app's Settings.

## The app's page

An invite's page can offer the iPhone app before anything else. Put the app's address on TestFlight or the App Store in `/etc/byobot/host.env` and restart the server:

```
BYOBOT_APP_LINK=https://testflight.apple.com/join/example
```

The button there copies the invite and opens that address. The app finds the invite when it opens for the first time.

If you build the app yourself for your own server it can also open invites by itself and save sign-in keys in the phone's password manager. Name your Apple team and the app's id here. Then set the same domain in the app as [its README](https://github.com/byobot/byobot/tree/main/apps/ios) describes:

```
BYOBOT_APP_ID=ABCDE12345.com.example.byobot
```

## Email

Your server can ask people for an email address when they join. Then you can write to all of them. You need this most after a break-in. An address can't sign anyone in or get back a lost key.

You need an account with a mail service that takes messages over SMTP. The service gives you a server name, a username and a password. It also gives you DNS records for your domain so your mail isn't taken for spam.

Make the key that reads the addresses. Run this on your own computer and not on the server:

```bash
byobot server notice_key
```

Save the notice key in your password manager. Anyone who has it and your server's files can read every address. The notice lock only seals them, so it can sit on the server. Put it in `/etc/byobot/host.env` with what your mail service gave you:

```
BYOBOT_MAIL_SERVER=smtp.example.com
BYOBOT_MAIL_USERNAME=example
BYOBOT_MAIL_PASSWORD=
BYOBOT_MAIL_FROM=byobot <hello@byobot.example.com>
BYOBOT_NOTICE_LOCK=
```

The server uses port 465. Add another to the name if your service needs it, as in `smtp.example.com:587`. Fill in all five and restart the server. From then on everyone who joins gives an address. A code goes to it once they've joined and they type it in the app to confirm the address. Nobody has to wait for the code to use byobot. Someone who joined earlier can add an address in the app's Settings. To stop asking empty all five.

To write to everyone put the message in a file on the server with the subject on its first line:

```bash
sudo install -o byobot -m 0600 notice.txt /var/lib/byobot/notice.txt
sudo systemd-run --pty --wait --quiet -p User=byobot -p EnvironmentFile=/etc/byobot/host.env -E BYOBOT_HOME=/var/lib/byobot byobot server notice /var/lib/byobot/notice.txt
```

It asks for the notice key and shows the message and who gets it. It sends nothing until you type `send`. Each person gets a message of their own. It then lists anyone it couldn't reach. Add `--profile alex` after `byobot` to write to one person.

Don't type the notice key on a server that someone else got into. Restore a backup on another computer. Make a new password at your mail service because the old one was on the server. Then run `byobot server notice` there with the same settings.

## Backups

`byobot backup DIR` copies every account and its logbook into a new folder. The logbooks stay locked in it. Each one opens with the sign-in key its person had when the backup was made, so tell people to keep an old key for a month after they make a new one. It's safe to run while the server is up. The backup service runs it every hour and sends an encrypted copy to [restic](https://restic.net). restic keeps hourly copies for two days and daily copies for a month. Sign-ins to services such as WHOOP aren't copied.

restic runs as its own user so the server can't read the secrets for your backups:

```bash
sudo useradd --system --home-dir /var/cache/byobot-restic --shell /usr/sbin/nologin byobot-backup
```

Make a bucket at a storage provider restic supports (the example is Backblaze B2's S3 address) and a key for that bucket alone. Then fill in the secrets in a file only root can read:

```bash
sudo install -m 0600 deploy/backup.env /etc/byobot/backup.env
sudoedit /etc/byobot/backup.env
```

`RESTIC_PASSWORD` encrypts every backup. Keep a copy somewhere other than the server because nothing can be restored without it. `BYOBOT_CHECK_URL` is optional. It's a check such as [Healthchecks.io](https://healthchecks.io) that emails you if backups stop. Give restic a short name that runs it with those secrets. Then make the repository and start the timer:

```bash
alias byobot-restic='</dev/null sudo systemd-run --pipe --wait --quiet -p User=byobot-backup -p EnvironmentFile=/etc/byobot/backup.env -p StateDirectory=byobot-restore -p CacheDirectory=byobot-restic -E RESTIC_CACHE_DIR=/var/cache/byobot-restic restic'
byobot-restic init
sudo systemctl enable --now byobot-backup.timer
sudo systemctl start byobot-backup && byobot-restic snapshots
```

To restore, stop the server, put the newest copy in place of the home and start it again:

```bash
sudo systemctl stop byobot
byobot-restic restore latest --target /var/lib/byobot-restore
sudo mv /var/lib/byobot /var/lib/byobot-before-restore
sudo mv /var/lib/byobot-restore/var/cache/byobot-backup/copy /var/lib/byobot
sudo systemctl start byobot
```

Then have each person sign in again on their phone and in their agent and connect WHOOP again. Remove `/var/lib/byobot-before-restore` and `/var/lib/byobot-restore` once everything works. Test a restore once before you rely on the backups.

## Shell

`deploy/shell.bash` colors the server's prompt. It also greets you at sign-in with the turtle and the byobot wordmark and version. Under them it shows the server's status: whether byobot is running, when it was last updated, how the last backup went and how much disk is free. `byobot-status` shows them again. To use it and turn off Ubuntu's own sign-in messages (the last sign-in among them):

```bash
sudo install -m 0644 deploy/shell.bash /etc/byobot/shell.bash
echo '. /etc/byobot/shell.bash' >> ~/.bashrc
touch ~/.hushlogin
```

## Update

The same command updates the server to the newest signed release:

```bash
sudo systemctl start byobot-update
```

To have the server do that by itself every 15 minutes:

```bash
sudo systemctl enable --now byobot-update.timer
```

A release is a git tag signed with a key in `/etc/byobot/signers`. The server ignores every other tag and never goes back to an older release. It builds the signed source as a user that can't read your logbooks. Then it copies the server's data, swaps the new version in and restarts. If the server doesn't come back within a minute it restores the previous version and its data and skips that release.

`journalctl -u byobot-update` shows what it did. It updates only the byobot program. When the files in `deploy/` change, copy them in again.

## Sign your own releases

To decide yourself what your server installs, sign releases of your own fork. Make a key on your computer and give it a passphrase:

```bash
ssh-keygen -t ed25519 -f ~/.ssh/byobot-release
```

On a Mac with Touch ID you can keep the key in the Mac's security chip instead. Nobody can copy it and each release asks for your fingerprint. If a command asks for a PIN press Enter:

```bash
sc_auth create-ctk-identity -l byobot-release -k p-256-ne -t bio
cd ~/.ssh && ssh-keygen -w /usr/lib/ssh-keychain.dylib -K -N ""
mv id_ecdsa_sk_rk_byobot-release byobot-release
mv id_ecdsa_sk_rk_byobot-release.pub byobot-release.pub
```

`-t bio` is what makes the Mac ask for the fingerprint. A server can only check that your key signed a release. It can't tell where the key is kept or whether someone gave a fingerprint.

Print the line that tells a server to trust it:

```bash
echo "byobot namespaces=\"git\" $(cat ~/.ssh/byobot-release.pub)"
```

On the server put that line in place of the maintainer's:

```bash
sudoedit /etc/byobot/signers
```

Point the server at your fork with `sudo systemctl edit byobot-update`:

```ini
[Service]
Environment=BYOBOT_UPDATE_REPO=you/byobot
```

Then run this in a clone of your fork for each release:

```bash
deploy/byobot-release
```

It lists what was merged since your last release and signs the newest `main` as the next one.
