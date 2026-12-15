# byobot.app

`public/` is the byobot.app home page. The project's server builds it and the docs from main every 10 minutes and serves them at byobot.app and docs.byobot.app. A failed build leaves the live sites as they were.

## Set up the server

From a checkout of the repo, on a server already running Caddy as in [docs/self-host.md](../docs/self-host.md), install mdbook:

```bash
cargo install mdbook --version 0.5.4 --locked
sudo install -m 0755 "$HOME/.cargo/bin/mdbook" /usr/local/bin/mdbook
```

Make the user that publishes, and install the script, its timer and the Caddy sites:

```bash
sudo useradd --system --home-dir /var/lib/byobot-site --shell /usr/sbin/nologin byobot-site
sudo install -m 0755 site/publish.sh /usr/local/bin/byobot-site-publish
sudo install -m 0644 site/byobot-site.service site/byobot-site.timer /etc/systemd/system/
sudo install -m 0644 site/Caddyfile /etc/caddy/byobot-site.caddy
echo 'import /etc/caddy/byobot-site.caddy' | sudo tee -a /etc/caddy/Caddyfile
```

Build once, then let the timer keep the sites current:

```bash
sudo systemctl daemon-reload
sudo systemctl start byobot-site
sudo systemctl enable --now byobot-site.timer
sudo systemctl reload caddy
```

`journalctl -u byobot-site` shows each build.
