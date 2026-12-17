# VPS services

The follower is `obc data serve prod` as the systemd unit `obc-data-serve`. It reads the bucket
and runs the routing, search and downloads services of each planner release that prod names.
Caddy sends `/planner-api/*` of `releases.openbikecomputer.com` to it. The follower gives each
client a fair share of each service by the last address of `X-Forwarded-For`, which Caddy writes
([spec](../../specs/obc-data-serve.md#serve)). Behind another proxy, such as Cloudflare, that
address is the proxy's, and every client behind it is one client. Data never comes from this
folder: `obc data publish prod` publishes it.

## Setup

`obc data deploy` checks the one-time setup over
SSH and print each missing step with its command: the user `obc-data`, `/opt/obc-data`, Rust,
uv and the uv Python of [`.python-version`](../../.python-version) of that user, `build-essential`,
Node of [`data/planner-runtime.toml`](../../data/planner-runtime.toml), the unit, and after the
first deploy the Caddy route. The site block imports `/etc/caddy/planner/*.caddy`. Caddy comes from
Debian's backports, 2.7 or later: an older Caddy keeps the old certificate for HTTP/3 after a
reload, and once it expires, Firefox and other HTTP/3 clients cannot reach the API.

The machine that deploys logs in as root with an SSH key, without a prompt. `obc data deploy` shows
the line of its public key to add on the VPS, and the fingerprint of the host key to compare with
the console of the hosting provider before `obc data deploy trust --expect FINGERPRINT` trusts it.

## Deploy

Deploy in a terminal:

```sh
obc data deploy                                  # the commit that runs, and what a deploy lacks
obc data deploy services --dry-run               # the commit of this checkout, and the commands
obc data deploy services --expect COMMIT         # deploy it in a run
```

`OBC_VPS_SSH` is an SSH host that logs in as root; `obc data deploy credential services` sets it
from standard input. The deploy runs:

```sh
tools/vps/deploy-services.sh --dry-run HOST   # print the commands, run none
tools/vps/deploy-services.sh HOST [COMMIT]     # COMMIT defaults to HEAD
```

- `obc data deploy` accepts the tip of `origin/develop` and its ancestors. The direct
  `deploy-services.sh` command skips this check.
- To deploy the latest merge, run `git fetch origin develop` and
  `git switch --detach origin/develop` before the dry run. For a rollback, check out
  the known-good commit instead. Verify `git rev-parse HEAD` before deploying.
- Each commit builds from nothing in `/opt/obc-data/<commit>`. The first build also installs the
  toolchain of `rust-toolchain.toml`.
- The deploy installs the unit of its commit and `obc-data.sysctl` as
  `/etc/sysctl.d/90-obc-data.conf`, and applies the limit when the kernel has a lower one. Then it
  switches to the new build and restarts the follower. A failed step before the switch leaves the
  build that runs.
- The routing service maps each file of its routing cells. When `vm.max_map_count` is lower than
  the files of an install need, the routing service does not start, and `journalctl -u
  obc-data-serve` shows its message. Install the sysctl file and run `sysctl --system`: the
  follower starts the service again at its next retry, with no download.
- `/opt/obc-data/previous` keeps the build before. To go back, deploy that commit again.
- A release in a format that the services do not read does not start. Deploy services that read
  it before `obc data publish prod` publishes it: the publish refuses a follower that answers
  another release manifest format, and waits up to 24 h for a follower that cannot read a layer,
  then leaves prod as it was.
- The follower keeps the objects of the releases that prod names, and nothing else, in
  `/var/lib/obc-data/store/follower/prod/`.
- The follower keeps the installed files in `/var/lib/obc-data/store/serve/prod/`. A restart
  installs nothing again. A rollback after a failed update downloads nothing while the disk kept
  its files.
- `journalctl -u obc-data-serve` shows why a release did not start.
- After a disk fault, read the installed routing cells of each release again. The command fails
  and names each file whose SHA-256 differs from the directory of its package:

  ```sh
  /opt/obc-data/current/target/release/planner-service ROUTE_CELLS --scrub
  ```

  `ROUTE_CELLS` is `route-cells/` of the install of the release,
  `/var/lib/obc-data/store/serve/prod/<planner id>/route-cells`. To repair the install, delete each
  file that the command names from `ROUTE_CELLS/cells/`, delete the marker `installed` of the
  install, and restart the follower: `systemctl restart obc-data-serve`. The next fetch downloads
  the objects of the routing package again, because the store deletes them after an install, and
  writes only the deleted files. The disk needs room for these objects. Until the install ends,
  the release does not serve: routing, search and downloads answer 503. For a large routing
  package, this can take hours.
- `/planner-api/version` gives the commit of the build, the layer formats that its services read
  and the format of the release manifest that it reads.

## The shield

While a flood overloads the server, Cloudflare can stand in front of
`releases.openbikecomputer.com`. It takes floods larger than the line of the server, and the rate
rule of the zone caps each address. It does not stop many addresses that each send a few heavy requests; the fair turns of
the follower are the defence against those. The shield is off otherwise: the privacy notice
(section 7.1) promises that search text and routes reach only this server, except during an
attack.

Turn it on in this order:

1. Caddy takes the client address from Cloudflare. Add the `servers` lines to the one global
   options block at the top of `/etc/caddy/Caddyfile`, with the
   IPv4 and IPv6 ranges of <https://www.cloudflare.com/ips/>:

   ```caddyfile
   {
   	servers {
   		trusted_proxies static 173.245.48.0/20 103.21.244.0/22 … 2400:cb00::/32 …
   		client_ip_headers CF-Connecting-IP
   	}
   }
   ```

   In `/etc/caddy/planner/obc-data-serve.caddy`, and in every other `reverse_proxy` of
   `releases.` to the follower, pass the client address on:

   ```caddyfile
   reverse_proxy 127.0.0.1:8710 {
   	header_up X-Forwarded-For {client_ip}
   }
   ```

   Then `systemctl reload caddy`. Without these lines, the follower sees each Cloudflare location
   as one client, and its riders share one turn. The setup of the VPS writes
   `obc-data-serve.caddy` again: repeat this step after it while the shield is on.
2. On the free plan, the rate rule counts `releases.` once it is proxied. With a host list (Pro),
   add `"releases.openbikecomputer.com"` to it ([rate limit](../../planner/README.md#rate-limit-rule)).
3. Set SSL/TLS of the zone to Full (strict) first: with Flexible, the redirect of Caddy to HTTPS
   loops. Then set every A and AAAA record of `releases` to Proxied. Leave Under Attack mode and
   Bot Fight Mode off: the web app and the phone cannot answer a challenge.
4. After the TTL of the records, allow TCP ports 80 and 443 of the VPS only from Cloudflare's IPv4
   and IPv6 ranges, and close UDP port 443 (HTTP/3), in the firewall of the VPS or of the hosting
   provider. Reject the rest rather than drop it, so open connections end at once. Otherwise the
   flood goes around the proxy to the address of the server, which DNS showed before. A request
   through another Cloudflare account still passes the firewall. Authenticated Origin Pulls closes
   that path only with a certificate of our own: Cloudflare's default one is the same for every
   account.

Turn it off when the rate rule has blocked no request to `releases.` for a day, in the reverse
order: open the firewall, set the records to DNS only, and after their TTL take `releases.` out
of the rule if you added it, and the lines out of Caddy. Caddy renews its certificate when a third
of its lifetime is left, so a shield of some days does not touch it.

## Reference

| File | Use |
| --- | --- |
| `deploy-services.sh` | Builds a commit on the VPS and restarts the follower; `obc data deploy services` runs it |
| `obc-data-serve.service` | The unit of the follower |
| `obc-data.sysctl` | `vm.max_map_count` for the memory maps of the routing service |
| `obc-data-serve.caddy` | The Caddy route of `/planner-api/*` |
