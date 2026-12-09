#!/usr/bin/env bash
# Watch Naphian sunucusunu Ubuntu 24.04 VDS'ye kurar ya da günceller.
# Kullanım (root olarak):
#   ANTHROPIC_API_KEY=... ACCESS_PASSWORD=... bash deploy.sh          # ilk kurulum
#   bash deploy.sh                                                     # güncelleme
# İsteğe bağlı: BRANCH=main DOMAIN=ornek.com
set -euo pipefail
BRANCH="${BRANCH:-main}"
REPO="https://github.com/xanaphian/film.git"
IP="$(curl -4 -s https://api.ipify.org || hostname -I | awk '{print $1}')"
DOMAIN="${DOMAIN:-${IP//./-}.sslip.io}"
ENV_FILE=/etc/naphian.env

export DEBIAN_FRONTEND=noninteractive
if ! command -v caddy >/dev/null || ! command -v git >/dev/null; then
  apt-get update -q
  apt-get install -y -q python3-venv python3-pip git caddy curl
fi
id naphian >/dev/null 2>&1 || useradd --system --home /opt/naphian --shell /usr/sbin/nologin naphian
mkdir -p /opt/naphian /var/lib/naphian
if [ -d /opt/naphian/src/.git ]; then
  git -C /opt/naphian/src fetch -q origin "$BRANCH"
  git -C /opt/naphian/src checkout -q -B "$BRANCH" FETCH_HEAD
else
  git clone -q --depth 1 -b "$BRANCH" "$REPO" /opt/naphian/src
fi
[ -d /opt/naphian/venv ] || python3 -m venv /opt/naphian/venv
/opt/naphian/venv/bin/pip install -q --upgrade pip
/opt/naphian/venv/bin/pip install -q -r /opt/naphian/src/server/requirements.txt

if [ ! -f "$ENV_FILE" ]; then
  : "${ANTHROPIC_API_KEY:?ilk kurulumda ANTHROPIC_API_KEY gerekli}"
  : "${ACCESS_PASSWORD:?ilk kurulumda ACCESS_PASSWORD gerekli}"
  umask 077
  cat > "$ENV_FILE" <<ENV
ANTHROPIC_API_KEY=$ANTHROPIC_API_KEY
ACCESS_PASSWORD=$ACCESS_PASSWORD
DATA_DIR=/var/lib/naphian
MONTHLY_BUDGET_USD=90
ENV
  chmod 600 "$ENV_FILE"
fi
chown -R naphian:naphian /var/lib/naphian

cat > /etc/systemd/system/naphian.service <<UNIT
[Unit]
Description=Watch Naphian API
After=network.target

[Service]
User=naphian
EnvironmentFile=$ENV_FILE
WorkingDirectory=/opt/naphian/src/server
ExecStart=/opt/naphian/venv/bin/uvicorn app:app --host 127.0.0.1 --port 8080 --proxy-headers --forwarded-allow-ips 127.0.0.1
Restart=always
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/naphian
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT

cat > /etc/caddy/Caddyfile <<CADDY
$DOMAIN {
	encode gzip
	request_body {
		max_size 10MB
	}
	reverse_proxy 127.0.0.1:8080
}
CADDY

if command -v ufw >/dev/null && ufw status | grep -q "Status: active"; then
  ufw allow 22/tcp; ufw allow 80/tcp; ufw allow 443/tcp
fi

systemctl daemon-reload
systemctl enable -q --now naphian
systemctl restart naphian
systemctl enable -q caddy
systemctl reload caddy 2>/dev/null || systemctl restart caddy
sleep 4
curl -s "http://127.0.0.1:8080/api/health" && echo
echo "Hazır: https://$DOMAIN"
