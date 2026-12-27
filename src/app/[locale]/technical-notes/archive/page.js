import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata } from '@/lib/archiveRoutes';

// Archive of /technical-notes (all). Shared logic: src/lib/archiveRoutes.js.
// Committed JSON only: fully prerendered.
export const dynamic = 'force-static';

export const generateMetadata = archiveMetadata('notes', 'all');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="notes" kind="all" params={await params} />;
}
