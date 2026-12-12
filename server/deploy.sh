#!/usr/bin/env bash
# Watch Naphian sunucusunu Ubuntu 24.04 VDS'ye kurar ya da günceller.
# Kullanım (root olarak):
#   ANTHROPIC_API_KEY=... ACCESS_PASSWORD=... bash deploy.sh          # ilk kurulum
#   bash deploy.sh                                                     # güncelleme
# İsteğe bağlı: BRANCH=main DOMAIN=ornek.com
#
# Sunucu çekirdeği (naphian-cekirdek, Rust) burada derlenir ve ayrı servis olarak
# 127.0.0.1:8081'de çalışır. Ortak anahtarlar /etc/naphian.env içinde:
#   TORBOX_API_KEY=...   TMDB_API_KEY=...
# (repoda ve uygulama exe'sinde bulunmaz).
set -euo pipefail
BRANCH="${BRANCH:-main}"
REPO="https://github.com/xanaphian/film.git"
IP="$(curl -4 -s https://api.ipify.org || hostname -I | awk '{print $1}')"
DOMAIN="${DOMAIN:-film.${IP//./-}.sslip.io}"
ENV_FILE=/etc/naphian.env

export DEBIAN_FRONTEND=noninteractive
# Sunucuda zaten nginx varsa (başka siteler) ona ayrı bir site eklenir, yoksa Caddy kullanılır.
if systemctl is-active -q nginx 2>/dev/null; then PROXY=nginx; else PROXY=caddy; fi
apt-get update -q
if [ "$PROXY" = nginx ]; then
  apt-get install -y -q python3-venv python3-pip git curl certbot python3-certbot-nginx
else
  apt-get install -y -q python3-venv python3-pip git curl caddy
fi
# çekirdeği derlemek için (yt-dlp imza çözümü için de node)
apt-get install -y -q build-essential pkg-config libssl-dev nodejs ffmpeg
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
# YouTube sık değişir: yt-dlp her güncellemede en son sürüme çekilir
/opt/naphian/venv/bin/pip install -q --upgrade "yt-dlp[default]"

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
# bellek biterse yalnız ffmpeg kapansın, site ayakta kalsın
OOMPolicy=continue
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/naphian
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT

if [ "$PROXY" = nginx ]; then
  systemctl disable --now caddy 2>/dev/null || true
  SITE=/etc/nginx/sites-available/naphian-api
  if [ ! -f "$SITE" ]; then
    cat > "$SITE" <<NGINX
server {
    listen 80;
    server_name $DOMAIN;
    client_max_body_size 10m;
    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host \$host;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_read_timeout 300s;
        proxy_send_timeout 300s;
    }
}
NGINX
    ln -sf "$SITE" /etc/nginx/sites-enabled/naphian-api
    if nginx -t; then systemctl reload nginx; else rm -f /etc/nginx/sites-enabled/naphian-api; exit 1; fi
    certbot --nginx -d "$DOMAIN" --non-interactive --agree-tos --register-unsafely-without-email --redirect
    nginx -t && systemctl reload nginx
  fi
  # YouTube akışı (/api/youtube/akis/): nginx ara belleğe almadan, uzun süre açık aktarsın
  if ! grep -q "api/youtube/akis" "$SITE"; then
    cp "$SITE" "$SITE.yedek"
    python3 - "$SITE" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
blok = """    location /api/youtube/akis/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header Range $http_range;
        proxy_buffering off;
        proxy_request_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
"""
s = s.replace("    location / {", blok + "    location / {")
open(p, "w").write(s)
PY
    if nginx -t; then systemctl reload nginx; else cp "$SITE.yedek" "$SITE"; exit 1; fi
  fi
  # Televizyon sayfası (/tv): eski akıllı TV'ler yeni sertifikaları (Let's Encrypt)
  # tanımadığından /tv, /api ve /v1 düz http ile de açılır; adresin kendisi /tv'ye,
  # gerisi https'e yönlenir.
  if ! grep -q "return 302 /tv" "$SITE"; then
    cp "$SITE" "$SITE.yedek"
    python3 - "$SITE" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
aktar = """        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 300s;
        proxy_send_timeout 300s;
"""
def blok(alan):
    return ("server {\n    listen 80;\n    listen [::]:80;\n    server_name " + alan + ";\n    client_max_body_size 10m;\n"
            + "".join("    location " + y + " {\n" + aktar + "    }\n" for y in ("= /tv", "/tv/", "/api/", "/v1/"))
            + "    location = / {\n        return 302 /tv;\n    }\n"
            + "    location / {\n        return 301 https://$host$request_uri;\n    }\n}\n")
# certbot'un yazdığı 80 numaralı port bloğu (yalnızca https'e yönlendirir)
yeni, n = re.subn(r"server \{\s*if \(\$host = [^)]*\) \{.*?\n\}\s*$",
                  lambda m: blok(re.search(r"server_name\s+([^;]+);", m.group(0)).group(1)), s, flags=re.S)
if n != 1:
    sys.exit("80 numaralı port bloğu bulunamadı")
open(p, "w").write(yeni)
PY
    if nginx -t; then systemctl reload nginx; else cp "$SITE.yedek" "$SITE"; exit 1; fi
  fi
  # Televizyona video aktarma (/api/tv/aktar/): uzun akış; film duraklatılınca bağlantı kesilmesin.
  # Hem https hem düz http bloğuna eklenir (televizyon sayfası http ile açılıyor).
  if ! grep -q "api/tv/aktar" "$SITE"; then
    cp "$SITE" "$SITE.yedek"
    python3 - "$SITE" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
blok = """    location /api/tv/aktar/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header Range $http_range;
        proxy_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
        send_timeout 3600s;
    }
"""
s = s.replace("    location / {", blok + "    location / {")
open(p, "w").write(s)
PY
    if nginx -t; then systemctl reload nginx; else cp "$SITE.yedek" "$SITE"; exit 1; fi
  fi
  # Katalog ve altyazı yanıtları sıkıştırılarak gitsin (televizyonun wifi'si yavaş)
  if ! grep -q "gzip_types" "$SITE"; then
    cp "$SITE" "$SITE.yedek"
    sed -i 's|^    client_max_body_size 10m;|&\n    gzip on;\n    gzip_proxied any;\n    gzip_min_length 1000;\n    gzip_types application/json;|' "$SITE"
    if nginx -t; then systemctl reload nginx; else cp "$SITE.yedek" "$SITE"; exit 1; fi
  fi
else
  cat > /etc/caddy/Caddyfile <<CADDY
$DOMAIN {
	encode gzip
	request_body {
		max_size 10MB
	}
	reverse_proxy 127.0.0.1:8080
}
CADDY
  systemctl enable -q caddy
  systemctl reload caddy 2>/dev/null || systemctl restart caddy
fi

if command -v ufw >/dev/null && ufw status | grep -q "Status: active"; then
  ufw allow 22/tcp; ufw allow 80/tcp; ufw allow 443/tcp
fi

# ---- sunucu çekirdeği: derle, kur, servis
if [ ! -x /root/.cargo/bin/cargo ]; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal
fi
/root/.cargo/bin/rustup update -q stable >/dev/null 2>&1 || true
mkdir -p /opt/naphian/bin
CARGO_TARGET_DIR=/opt/naphian/target /root/.cargo/bin/cargo build -q --release \
  --manifest-path /opt/naphian/src/Cargo.toml --bin naphian-cekirdek --no-default-features --features sunucu
install -m 755 /opt/naphian/target/release/naphian-cekirdek /opt/naphian/bin/naphian-cekirdek

cat > /etc/systemd/system/naphian-cekirdek.service <<UNIT
[Unit]
Description=Watch Naphian sunucu çekirdeği
After=network.target

[Service]
User=naphian
EnvironmentFile=$ENV_FILE
ExecStart=/opt/naphian/bin/naphian-cekirdek
# altyazı önbelleği (OpenSubtitles günlük indirme sınırı düşük)
StateDirectory=naphian-cekirdek
Restart=always
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT

systemctl daemon-reload
systemctl enable -q --now naphian-cekirdek
systemctl restart naphian-cekirdek
systemctl enable -q --now naphian
systemctl restart naphian
sleep 4
curl -s "http://127.0.0.1:8080/api/health" && echo
curl -s "http://127.0.0.1:8081/saglik" && echo
echo "Hazır: https://$DOMAIN"
