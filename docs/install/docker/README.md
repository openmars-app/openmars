# Docker

## Building the images

Both Dockerfiles expect to be built from the repo root. The game's art and audio are in Git LFS, so pull them first.

```bash
git lfs pull
docker build -t openmars-api -f backend/Dockerfile .
docker build -t openmars-web -f frontend/Dockerfile .
```

## Running the game

Minimal setup -- API and web, no bug reporting:

```bash
docker network create openmars
docker run -d --network openmars --name api openmars-api
docker run -d --network openmars --name web -p 3000:3000 openmars-web
```

Or use the example compose file in this directory:

```bash
docker compose up -d
```

Game is at `http://localhost:3000`. Nginx serves the web build and proxies `/api` and `/ws` to the internal API container.

## Running with bug reporting

The GitHub App private key should be bind-mounted into the container as a file, not passed as an env var. The `:ro` flag makes it read-only inside the container.

```bash
docker run -d --network openmars --name api \
  -v /path/to/private-key.pem:/etc/secrets/github/private-key.pem:ro \
  -e GITHUB_APP_ID=<app-id> \
  -e GITHUB_INSTALLATION_ID=<installation-id> \
  -e GITHUB_PRIVATE_KEY_PATH=/etc/secrets/github/private-key.pem \
  -e GITHUB_REPO_OWNER=<owner> \
  -e GITHUB_REPO_NAME=<repo> \
  -e CLAUDE_CODE_OAUTH_TOKEN=<token> \
  openmars-api
```

If you're on Fedora or another SELinux system, you may need `:z` instead of `:ro` on the volume mount so the container process can actually read the file.

## Running behind a reverse proxy

Point the public proxy at the web service on port 3000. Keep the API internal. See the [overview](../README.md) for the WebSocket timeouts it needs.

## Note on the private key

Bind-mounting keeps the key out of the image and out of environment variables, but the file still lives on the host disk. For a more locked-down setup, consider Kubernetes secrets (mounted as tmpfs) or Docker secrets in Swarm mode.
