import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata } from '@/lib/archiveRoutes';

// Archive of /docs/blogs (all). Shared logic: src/lib/archiveRoutes.js.
// ISR like the blog detail pages: refreshed hourly, busted with the `cms-posts` tag.
export const revalidate = 3600;

export const generateMetadata = archiveMetadata('blog', 'all');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="blog" kind="all" params={await params} />;
}
