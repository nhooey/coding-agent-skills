# VPN and blocked domains

_When a domain refuses a request, check whether traffic traversed a VPN and suggest excluding the domain or connecting the VPN._

## Identifying a block

- **Refusals:** HTTP 403 or 429 on a normally valid request, "Access denied"/"Request blocked", Cloudflare/Akamai bot challenges ("Just a moment…", "Verify you are human"), or single-domain connection resets/TLS failures.
- **Geo-blocks:** HTTP 451, "not available in your country or region", or an ISP block page.
- Not a block: HTTP 404, 401, or malformed requests.

## Checking VPN routing (macOS)

```bash
route -n get "$(dig +short example.com | tail -1)" | awk '/interface/ {print $2}'
scutil --nc list | grep Connected
```

A `utun` interface indicates tunnel routing; `scutil --nc list` names connected VPNs.
Private-only tunnels (such as Tailscale without an exit node) do not route public addresses.

## Action

| Blocked while | Suggest                                                                         |
| ------------- | ------------------------------------------------------------------------------- |
| On VPN        | Exclude the domain in the VPN app's split-tunnelling/exclusion list, then retry |
| Off VPN       | Connect the VPN to a serving location (or route the domain there), then retry   |

- Name the domain and VPN app found, and ask via [`questions.md`](questions.md).
- Never modify, connect, or disconnect the user's VPN settings yourself.
- Never solve or bypass a CAPTCHA/bot challenge, loop retries, or spoof user agents; report the block and continue unrelated work if available.
- Preferences (`coding-agent-vpn-blocked-domains.preferences.md` or `coding-agent-workflows.preferences.md`) may name the VPN app, its exclusion list location, and known domains.
