import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /insights (month). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('insights', 'month');
export const generateMetadata = archiveMetadata('insights', 'month');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="insights" kind="month" params={await params} />;
}
