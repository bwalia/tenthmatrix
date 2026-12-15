import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /technical-notes (page). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('notes', 'page');
export const generateMetadata = archiveMetadata('notes', 'page');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="notes" kind="page" params={await params} />;
}
