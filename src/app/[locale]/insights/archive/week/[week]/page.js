import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /insights (week). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('insights', 'week');
export const generateMetadata = archiveMetadata('insights', 'week');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="insights" kind="week" params={await params} />;
}
