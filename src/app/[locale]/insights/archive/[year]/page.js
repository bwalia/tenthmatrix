import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /insights (year). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('insights', 'year');
export const generateMetadata = archiveMetadata('insights', 'year');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="insights" kind="year" params={await params} />;
}
