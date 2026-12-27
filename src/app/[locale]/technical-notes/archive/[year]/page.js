import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /technical-notes (year). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateStaticParams = archiveStaticParams('notes', 'year');
export const generateMetadata = archiveMetadata('notes', 'year');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="notes" kind="year" params={await params} />;
}
