#!/usr/bin/env bash
# Checks the class server and LiveKit. Changes nothing. Run on the server: sudo ./check.sh
cd "$(dirname "$0")"
good() { echo "OK       $1"; }
bad() { echo "PROBLEM  $1"; }

if [ -f .env ] && ! grep -qE '^LIVEKIT_API_(KEY|SECRET)=$' .env; then good ".env is filled in"; else bad ".env is missing or not filled in"; fi
for f in server.mjs relay.mjs public/index.html certs/server.crt certs/server.key; do [ -e "$f" ] || bad "$f is missing"; done

answer=$(curl -s -m 10 --noproxy apnadesk-class,127.0.0.1 --cacert certs/class-ca.pem --connect-to apnadesk-class:7443:127.0.0.1:7443 -H 'Host: 127.0.0.1:1' https://apnadesk-class:7443/api/challenge)
case "$answer" in *nonce*) good "class server answers on 7443" ;; *) bad "class server does not answer on 7443. See: docker compose logs --tail 50" ;; esac
page=$(curl -s -m 10 --noproxy apnadesk-class,127.0.0.1 --cacert certs/class-ca.pem --connect-to apnadesk-class:7443:127.0.0.1:7443 -H 'Host: 127.0.0.1:1' https://apnadesk-class:7443/ | grep -o 'Class server v[0-9.]*')
[ -n "$page" ] && good "$page is running" || bad "an old class server is running (no version). Run: docker compose up -d --force-recreate"

code=$(curl -s -m 5 --noproxy 127.0.0.1 -o /dev/null -w '%{http_code}' http://127.0.0.1:7880/)
[ "$code" = 200 ] && good "LiveKit answers on 127.0.0.1:7880" || bad "LiveKit does not answer on 127.0.0.1:7880 (M1)"
timeout 3 bash -c '</dev/tcp/127.0.0.1/7881' 2>/dev/null && good "LiveKit listens on TCP 7881" || bad "LiveKit is not listening on TCP 7881"
for c in $(docker ps --format '{{.Names}}' 2>/dev/null | grep -i livekit); do
  net=$(docker inspect -f '{{.HostConfig.NetworkMode}}' "$c")
  [ "$net" = host ] && good "container $c uses the host network" || bad "container $c uses network \"$net\". Set network_mode: host"
done
if command -v docker >/dev/null; then
  docker compose logs --tail 400 2>/dev/null | grep -E 'LiveKit answers|database can be read|PROBLEM' | tail -6
fi
echo "Also check in AWS: TCP 7443, TCP 7881 and UDP 50000-50100 open; TCP 7880 closed; and use_external_ip: true in livekit.yaml."
