import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /docs/blogs (week). Shared logic: src/lib/archiveRoutes.js.
// ISR like the blog detail pages: refreshed hourly, busted with the `cms-posts` tag.
export const revalidate = 3600;

export const generateStaticParams = archiveStaticParams('blog', 'week');
export const generateMetadata = archiveMetadata('blog', 'week');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="blog" kind="week" params={await params} />;
}
