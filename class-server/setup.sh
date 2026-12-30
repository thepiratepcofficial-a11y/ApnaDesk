#!/usr/bin/env bash
# Run once on the server, in this folder. Safe to run again: it never replaces the CA.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
mkdir -p certs private
if [ ! -f private/ca.key ]; then
  openssl ecparam -name prime256v1 -genkey -noout -out private/ca.key
  openssl req -x509 -new -key private/ca.key -sha256 -days 7300 -out certs/class-ca.pem \
    -subj "/CN=ApnaDesk Class CA" \
    -addext "basicConstraints=critical,CA:TRUE,pathlen:0" -addext "keyUsage=critical,keyCertSign,cRLSign"
fi
# The server certificate can be renewed at any time without a new app.
openssl ecparam -name prime256v1 -genkey -noout -out certs/server.key
openssl req -new -key certs/server.key -subj "/CN=apnadesk-class" -out private/server.csr
openssl x509 -req -in private/server.csr -CA certs/class-ca.pem -CAkey private/ca.key -CAcreateserial -CAserial private/ca.srl \
  -sha256 -days 1825 -out certs/server.crt \
  -extfile <(printf 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:apnadesk-class\n')
chmod 755 certs; chmod 644 certs/class-ca.pem certs/server.crt
# Only the class service (user 1000 in the container) may read this key.
if [ "$(id -u)" = 0 ]; then chown 1000:1000 certs/server.key; fi
chmod 600 certs/server.key
[ -f .env ] || { cp .env.example .env; echo "Now edit .env"; }
echo "Copy certs/class-ca.pem into the app repo as apnadesk-assets/class-ca.pem (it is public)."
echo "Keep private/ca.key safe and never put it in GitHub."
