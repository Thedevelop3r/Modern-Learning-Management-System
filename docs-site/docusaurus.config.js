// @ts-check
import {themes as prismThemes} from 'prism-react-renderer';

/** @type {import('@docusaurus/types').Config} */
const config = {
  title: 'Modern LMS Docs',
  tagline: 'Documentation for the Modern LMS platform — for users, developers, and the organisations that run it',
  favicon: 'img/favicon.ico',

  future: {
    v4: true,
  },

  url: 'https://docs.modernlms.example.com',
  baseUrl: '/',

  onBrokenLinks: 'throw',
  onBrokenAnchors: 'warn',

  i18n: {
    defaultLocale: 'en',
    locales: ['en'],
  },

  presets: [
    [
      'classic',
      /** @type {import('@docusaurus/preset-classic').Options} */
      ({
        docs: {
          id: 'default',
          path: 'docs',
          routeBasePath: 'docs',
          sidebarPath: './sidebars.js',
          },
        blog: false,
        theme: {
          customCss: './src/css/custom.css',
        },
      }),
    ],
  ],

  plugins: [
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'users',
        path: 'users-docs',
        routeBasePath: 'users',
        sidebarPath: './sidebars-users.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'enterprise',
        path: 'enterprise-docs',
        routeBasePath: 'enterprise',
        sidebarPath: './sidebars-enterprise.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'architecture',
        path: 'architecture-docs',
        routeBasePath: 'architecture',
        sidebarPath: './sidebars-architecture.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'backend',
        path: 'backend-docs',
        routeBasePath: 'backend',
        sidebarPath: './sidebars-backend.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'frontend',
        path: 'frontend-docs',
        routeBasePath: 'frontend',
        sidebarPath: './sidebars-frontend.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'api',
        path: 'api-docs',
        routeBasePath: 'api',
        sidebarPath: './sidebars-api.js',
      },
    ],
    [
      '@docusaurus/plugin-content-docs',
      {
        id: 'deployment',
        path: 'deployment-docs',
        routeBasePath: 'deployment',
        sidebarPath: './sidebars-deployment.js',
      },
    ],
    [
      '@easyops-cn/docusaurus-search-local',
      /** @type {import('@easyops-cn/docusaurus-search-local').PluginOptions} */
      ({
        hashed: true,
        docsRouteBasePath: [
          '/docs',
          '/users',
          '/enterprise',
          '/architecture',
          '/backend',
          '/frontend',
          '/api',
          '/deployment',
        ],
        indexBlog: false,
        language: ['en'],
      }),
    ],
  ],

  themeConfig:
    /** @type {import('@docusaurus/preset-classic').ThemeConfig} */
    ({
      colorMode: {
        respectPrefersColorScheme: true,
      },
      navbar: {
        title: 'Modern LMS',
        logo: {
          alt: 'Modern LMS',
          src: 'img/logo.svg',
        },
        items: [
          {to: '/docs/intro', label: 'Overview', position: 'left'},
          {to: '/users/intro', label: 'User Guide', position: 'left'},
          {to: '/enterprise/intro', label: 'Enterprise & Admin', position: 'left'},
          {to: '/architecture/intro', label: 'Architecture', position: 'left'},
          {
            type: 'dropdown',
            label: 'Development',
            position: 'left',
            items: [
              {to: '/backend/intro', label: 'Backend'},
              {to: '/frontend/intro', label: 'Frontend'},
              {to: '/api/intro', label: 'API Reference'},
            ],
          },
          {to: '/deployment/intro', label: 'Deployment & Ops', position: 'left'},
        ],
      },
      footer: {
        style: 'dark',
        links: [
          {
            title: 'Documentation',
            items: [
              {label: 'Overview', to: '/docs/intro'},
              {label: 'User Guide', to: '/users/intro'},
              {label: 'Enterprise & Admin', to: '/enterprise/intro'},
              {label: 'Architecture', to: '/architecture/intro'},
            ],
          },
          {
            title: 'Development',
            items: [
              {label: 'Backend', to: '/backend/intro'},
              {label: 'Frontend', to: '/frontend/intro'},
              {label: 'API Reference', to: '/api/intro'},
              {label: 'Deployment & Ops', to: '/deployment/intro'},
            ],
          },
        ],
        copyright: `Copyright © ${new Date().getFullYear()} Bilal Amjad. Modern LMS is released under the MIT License.`,
      },
      prism: {
        theme: prismThemes.github,
        darkTheme: prismThemes.dracula,
        additionalLanguages: ['rust', 'bash', 'yaml', 'sql', 'diff', 'json'],
      },
    }),
};

export default config;
