# Docker

## Building the image

The Dockerfile expects to be built from the repo root. The game's art and audio are in Git LFS, so pull them first.

```bash
git lfs pull
docker build -t openmars .
```

## Running the game

The `docker-compose.yaml` in the repo root runs the published image, locally or on a server:

```bash
git clone https://github.com/openmars-app/openmars.git
cd openmars
cp .env.example .env
docker compose up -d
```

To run an image you built yourself, without bug reporting:

```bash
docker run -d --name openmars -p 3001:3001 openmars
```

Game is at `http://localhost:3001`. The same server answers the page, the API and the WebSocket.

## Deploying with Dokploy

Create a Compose service from this repo with the compose path `docker-compose.yaml`, and set every variable from `.env.example` in its environment. Inside the Compose network the app listens on port 3000, which is the port for a Dokploy domain or a Cloudflare tunnel (`http://frontend:3000`). For the tunnel, set `COMPOSE_PROFILES=cloudflare` and `TUNNEL_TOKEN`.

Stop Dokploy from downloading the Git LFS art on every deploy (run once on the server):

```bash
docker service update --env-add GIT_LFS_SKIP_SMUDGE=1 dokploy
```

The Release workflow redeploys the service after each release when these are set on the GitHub repo:

| Name | Kind | Value |
|------|------|-------|
| `AUTO_DEPLOY_NODE` | Variable | `true` |
| `DOKPLOY_SOURCE_BRANCH` | Variable | The branch the Dokploy service uses |
| `DOKPLOY_OPENMARS_WEBHOOK_URL` | Secret | The service's webhook URL, with Auto Deploy on |

Each release shows up in Dokploy's deployments under its tag. To roll back, set `OPENMARS_IMAGE` to an older release tag and redeploy.

## Running with bug reporting

The GitHub App private key should be bind-mounted into the container as a file, not passed as an env var. The `:ro` flag makes it read-only inside the container.

```bash
docker run -d --name openmars \
  -p 3001:3001 \
  -v /path/to/private-key.pem:/etc/secrets/github/private-key.pem:ro \
  -e GITHUB_APP_ID=<app-id> \
  -e GITHUB_INSTALLATION_ID=<installation-id> \
  -e GITHUB_PRIVATE_KEY_PATH=/etc/secrets/github/private-key.pem \
  -e GITHUB_REPO_OWNER=<owner> \
  -e GITHUB_REPO_NAME=<repo> \
  -e CLAUDE_CODE_OAUTH_TOKEN=<token> \
  openmars
```

If you're on Fedora or another SELinux system, you may need `:z` instead of `:ro` on the volume mount so the container process can actually read the file.

## Running behind a reverse proxy

Point the proxy at port 3001 for every path. See the [overview](../README.md) for the WebSocket timeouts it needs.

## Note on the private key

Bind-mounting keeps the key out of the image and out of environment variables, but the file still lives on the host disk. For a more locked-down setup, consider Kubernetes secrets (mounted as tmpfs) or Docker secrets in Swarm mode.
