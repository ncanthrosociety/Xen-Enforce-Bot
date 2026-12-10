# Deploying `xeb`

This covers a **test deployment** with a test bot and an empty database. Copying the old
bot's data and switching production over are not written yet.

## Before you start

- A host with Docker and Compose.
- The `nginx-proxy` stack (with its certificate companion) running, and its `nginx-proxy`
  network.
- A DNS name pointing at the host, allowed for your hCaptcha site key.
- **A test bot** made with @BotFather. Never the live bot's token: two programs reading one
  bot's updates take them from each other.
- A test group that is a supergroup, with the test bot as an administrator allowed to
  **delete messages** and **ban users**.

## Start

```sh
git clone -b rewrite/parity-suite git@github.com:ncanthrosociety/Xen-Enforce-Bot.git
cd Xen-Enforce-Bot
cp .env.xeb.example .env      # then fill it in
chmod 600 .env
docker compose -f docker-compose.xeb.yaml up -d --build
docker compose -f docker-compose.xeb.yaml exec app xeb check
docker compose -f docker-compose.xeb.yaml logs -f app
```

`xeb check` reports the settings, database and keys. The log should say
`connected to Telegram`.

## Try it in the test group

1. Join with a second account: a welcome with a link appears.
2. Open the link, solve the CAPTCHA: the welcome and join message go, and the success is
   announced.
3. `/xesetverifytime 1`, join again and wait: the member is removed for two minutes.
4. `/xesetmessage` with accented or non-Latin text and `%ACTURL`.
5. `/xenablefilter verifymute`, join again: muted until verified.
6. `/xenablefilter mediadelay`: media is refused for a while after verifying.

Telegram does not let an administrator be muted or banned, so use an ordinary account.

## Update

```sh
git pull
docker compose -f docker-compose.xeb.yaml up -d --build
```

## Wipe the test data

This deletes the **new** database only. The old stack's volume belongs to another project.

```sh
docker compose -f docker-compose.xeb.yaml down -v
```

## Known gap

The program never logs a verification link. The external `nginx-proxy` logs full addresses
by default, link included; settle that before production.

The program takes the visitor's address from the `X-Real-IP` header `nginx-proxy` sets. A
custom `/etc/nginx/proxy.conf` on the proxy replaces those headers and must set it too.
