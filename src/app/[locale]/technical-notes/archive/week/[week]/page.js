import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /technical-notes (week). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('notes', 'week');
export const generateMetadata = archiveMetadata('notes', 'week');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="notes" kind="week" params={await params} />;
}
