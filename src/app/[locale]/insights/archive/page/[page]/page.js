import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /insights (page). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('insights', 'page');
export const generateMetadata = archiveMetadata('insights', 'page');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="insights" kind="page" params={await params} />;
}
