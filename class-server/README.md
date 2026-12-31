# ApnaDesk Live Class server

Runs next to hbbs/hbbr and LiveKit on the same EC2. No domain, no accounts.

## Install (once)

1. Copy this folder to the server, for example `/opt/apnadesk-class`.
2. `sudo ./setup.sh` makes the certificates and `.env`.
3. Fill in `.env`: the LiveKit key and secret, and the hbbs folder. To find that folder: `sudo find / -name db_v2.sqlite3 2>/dev/null`
4. `sudo docker compose up -d`, then `sudo docker compose logs --tail 20`. It should say `ApnaDesk Live Class on port 7443`.
5. AWS security group:
   - open **TCP 7443** to everyone
   - keep **TCP 7881** and **UDP 50000-50100** open (LiveKit media). If they are blocked, the class still works: sound and screen then travel through 7443, with a little more delay.
   - **remove TCP 7880**: signalling now goes through 7443, and an open 7880 would skip our checks
6. LiveKit must know its public address. In `livekit.yaml`: `rtc: { use_external_ip: true }`.
7. Copy `certs/class-ca.pem` to the app repo as `apnadesk-assets/class-ca.pem` and build the app. This file is public.
8. Back up `private/ca.key` somewhere safe and offline. If it is lost, a new server needs a new app version. If it leaks, make a new one.

## Check

On the server: `sudo ./check.sh`. It tells you which part is wrong.
When a teacher sees a problem, the reason is also in `sudo docker compose logs --tail 50` (lines with `PROBLEM` or `WINDOW`):
- **M1** LiveKit is not running or not on 127.0.0.1:7880
- **M2** the key or secret in `.env` is not the one in `livekit.yaml`
- **M3** LiveKit gave another error (it is in the log line)
- **M4** the hbbs database cannot be read

LiveKit in Docker must use `network_mode: host`, and its UDP ports must be in `MEDIA_UDP` in `docker-compose.yml`.

From your own PC: `curl --cacert class-ca.pem --connect-to apnadesk-class:7443:32.237.31.95:7443 -H "Host: 127.0.0.1:1" https://apnadesk-class:7443/api/challenge`
It should print a `nonce`. A time-out means the security group is closed.

Log says `hbbs database error`: the `HBBS_DIR` is wrong, or user 1000 cannot read `db_v2.sqlite3` (`sudo chmod a+r db_v2.sqlite3*`). Do not loosen `id_ed25519`.

## Change the server later

`server.mjs`, `relay.mjs`, `docker-compose.yml` and `public/` can be updated without a new app version. Never overwrite `.env`, `certs/` or `private/`. Then run `sudo docker compose up -d --force-recreate`.
`sudo ./setup.sh` renews the server certificate (valid 5 years) and keeps the CA.
