# Modern LMS documentation site

The documentation website for Modern LMS, built with
[Docusaurus](https://docusaurus.io/). It has sections for users, school
administrators, architecture, the backend, the frontend, the API, and
deployment.

## Run it locally

```sh
npm install
npm start          # http://localhost:3000, reloads as you edit
```

## Build it

```sh
npm run build      # writes a static site to build/
npm run serve      # previews the built site
```

The `build/` folder can be served by any static web host.

## Where things are

| Folder | Section |
|---|---|
| `docs/` | Overview |
| `users-docs/` | User guide |
| `enterprise-docs/` | Administration |
| `architecture-docs/` | Architecture |
| `backend-docs/` | Backend development |
| `frontend-docs/` | Frontend development |
| `api-docs/` | API reference |
| `deployment-docs/` | Deployment and operations |

Each section has its own sidebar file (`sidebars-*.js`). To add a page, add
a Markdown file to the section's folder; the sidebar picks it up
automatically.
