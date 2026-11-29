# Builds the Next.js frontend (web/) into a minimal, non-root image using
# its standalone output (next.config.ts's own output: "standalone").
#
#   docker build -f infra/docker/frontend.Dockerfile -t mlms/web \
#     --build-arg NEXT_PUBLIC_DEV_TENANT_HOST=localhost:8080 \
#     --build-arg NEXT_PUBLIC_PLATFORM_API_HOST=localhost:8081 \
#     .
#   docker run --rm -p 3000:3000 mlms/web
#
# NEXT_PUBLIC_* vars (web/.env.example lists every one this app reads) are
# baked into the client bundle at build time, not read at container
# start, so they're --build-arg above, never `docker run -e` — see
# compose.yaml's own `web` service for the same pattern.

FROM node:22-slim AS deps
WORKDIR /src
COPY web/package.json web/package-lock.json ./
RUN npm ci

FROM node:22-slim AS build
WORKDIR /src
COPY --from=deps /src/node_modules ./node_modules
COPY web/ .
ARG NEXT_PUBLIC_API_SCHEME
ARG NEXT_PUBLIC_API_HOST_TEMPLATE
ARG NEXT_PUBLIC_DEV_TENANT_HOST
ARG NEXT_PUBLIC_DEFAULT_TENANT
ARG NEXT_PUBLIC_PLATFORM_API_ORIGIN
ARG NEXT_PUBLIC_PLATFORM_API_HOST
RUN npm run build

# distroless's nodejs variant already sets ENTRYPOINT to its node binary;
# only the script to run needs naming.
FROM gcr.io/distroless/nodejs22-debian12:nonroot AS runner
WORKDIR /app
COPY --from=build /src/.next/standalone ./
COPY --from=build /src/.next/static ./.next/static
COPY --from=build /src/public ./public
USER nonroot
EXPOSE 3000
ENV PORT=3000 HOSTNAME=0.0.0.0
CMD ["server.js"]
