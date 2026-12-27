import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /technical-notes (month). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('notes', 'month');
export const generateMetadata = archiveMetadata('notes', 'month');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="notes" kind="month" params={await params} />;
}
