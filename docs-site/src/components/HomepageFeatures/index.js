import clsx from 'clsx';
import Link from '@docusaurus/Link';
import Heading from '@theme/Heading';
import styles from './styles.module.css';

const AudienceList = [
  {
    title: 'User Guide',
    to: '/users/intro',
    description:
      'For students, teachers, school staff and guardians using Modern LMS day to day: enrolling, teaching, grading, attendance, live classes, chat and more.',
  },
  {
    title: 'Enterprise & Admin',
    to: '/enterprise/intro',
    description:
      'For organisation admins and IT decision-makers: custom domains and email, security, compliance and the platform console.',
  },
  {
    title: 'Architecture',
    to: '/architecture/intro',
    description:
      'The system as a whole: multi-tenancy model, services, data flow, the live-class SFU, and the architecture decisions behind them.',
  },
  {
    title: 'Backend Development',
    to: '/backend/intro',
    description:
      'For backend contributors: the Rust workspace, services and crates, the auth/RBAC model, the database-per-tenant approach, and how to add an endpoint.',
  },
  {
    title: 'Frontend Development',
    to: '/frontend/intro',
    description:
      'For Next.js contributors: the app structure, the feature module pattern, TanStack Query, routing, and how to add a feature.',
  },
  {
    title: 'API Reference',
    to: '/api/intro',
    description:
      'Endpoint-by-endpoint reference for the tenant-facing and platform APIs, organised by domain, plus how to generate the full OpenAPI reference.',
  },
  {
    title: 'Deployment & Operations',
    to: '/deployment/intro',
    description:
      'For provisioners, platform operators and self-hosting teams: the dev stack, configuration, secrets, provisioning, scaling, migrations and releases.',
  },
];

function Audience({title, to, description}) {
  return (
    <div className={clsx('col col--4')}>
      <Link to={to} className={styles.card}>
        <div className="card margin-bottom--lg padding--lg">
          <Heading as="h3">{title}</Heading>
          <p>{description}</p>
        </div>
      </Link>
    </div>
  );
}

export default function HomepageFeatures() {
  return (
    <section className={styles.features}>
      <div className="container">
        <div className="row">
          {AudienceList.map((props, idx) => (
            <Audience key={idx} {...props} />
          ))}
        </div>
      </div>
    </section>
  );
}
