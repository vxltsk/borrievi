#!/usr/bin/env bash
# BorrieVI Multiplayer Server - 1-Line Ubuntu/Debian VPS Installer
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/vxltsk/borrievi/main/multiplayer/install-vps.sh | sudo bash
set -euo pipefail

REPO_URL="https://github.com/vxltsk/borrievi.git"
INSTALL_DIR="/opt/borrievi-mp"
SERVICE_NAME="borrievi-mp"
UDP_PORT="${PORT:-7777}"
HTTP_PORT="${HTTP_PORT:-7778}"
MAX_PLAYERS="${MAX_PLAYERS:-32}"
SERVER_NAME="${SERVER_NAME:-BorrieVI Freeroam}"

echo "=================================================="
echo "  BorrieVI Multiplayer Server - VPS Installer"
echo "=================================================="

if [[ $EUID -ne 0 ]]; then
  echo "Please run as root (use: curl -fsSL ... | sudo bash)"
  exit 1
fi

echo "[1/5] Installing system dependencies..."
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq git curl build-essential pkg-config libssl-dev ca-certificates

if ! command -v cargo >/dev/null 2>&1; then
  echo "[2/5] Installing Rust toolchain..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
export PATH="$HOME/.cargo/bin:/root/.cargo/bin:$PATH"

echo "[3/5] Cloning & building borrievi-mp-server..."
if [[ -d "$INSTALL_DIR/.git" ]]; then
  git -C "$INSTALL_DIR" fetch origin main
  git -C "$INSTALL_DIR" reset --hard origin/main
else
  rm -rf "$INSTALL_DIR"
  git clone --depth 1 "$REPO_URL" "$INSTALL_DIR"
fi

cargo build --release --manifest-path "$INSTALL_DIR/multiplayer/server/Cargo.toml"
install -m 0755 "$INSTALL_DIR/multiplayer/server/target/release/borrievi-mp-server" /usr/local/bin/borrievi-mp-server

echo "[4/5] Configuring systemd service & firewall..."
cat >/etc/borrievi-mp.env <<EOF
SERVER_NAME=${SERVER_NAME}
PORT=${UDP_PORT}
HTTP_PORT=${HTTP_PORT}
MAX_PLAYERS=${MAX_PLAYERS}
RUST_LOG=info
EOF

cat >/etc/systemd/system/${SERVICE_NAME}.service <<EOF
[Unit]
Description=BorrieVI Multiplayer Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
EnvironmentFile=/etc/borrievi-mp.env
ExecStart=/usr/local/bin/borrievi-mp-server
Restart=always
RestartSec=3
LimitNOFILE=65535

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now "${SERVICE_NAME}"

if command -v ufw >/dev/null 2>&1; then
  ufw allow "${UDP_PORT}/udp" >/dev/null 2>&1 || true
  ufw allow "${HTTP_PORT}/tcp" >/dev/null 2>&1 || true
fi

PUBLIC_IP="$(curl -fsS --max-time 4 https://api.ipify.org 2>/dev/null || hostname -I | awk '{print $1}')"

echo ""
echo "=================================================="
echo "  BorrieVI Multiplayer Server is LIVE!"
echo "=================================================="
echo "  Server Name : ${SERVER_NAME}"
echo "  Connect IP  : ${PUBLIC_IP}:${HTTP_PORT}"
echo "  UDP Sync    : ${PUBLIC_IP}:${UDP_PORT}"
echo "  Live Status : http://${PUBLIC_IP}:${HTTP_PORT}/status"
echo ""
echo "  Manage:  systemctl status ${SERVICE_NAME}"
echo "  Logs:    journalctl -u ${SERVICE_NAME} -f"
echo "  Config:  /etc/borrievi-mp.env (then: systemctl restart ${SERVICE_NAME})"
echo "=================================================="
