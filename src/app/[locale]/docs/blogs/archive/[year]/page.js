import FullArchivePage from '@/app/components/blog/FullArchivePage';
import { archiveMetadata, archiveStaticParams } from '@/lib/archiveRoutes';

// Archive of /docs/blogs (year). Shared logic: src/lib/archiveRoutes.js.
// ISR like the blog detail pages: refreshed hourly, busted with the `cms-posts` tag.
export const revalidate = 3600;

export const generateStaticParams = archiveStaticParams('blog', 'year');
export const generateMetadata = archiveMetadata('blog', 'year');

export default async function ArchivePage({ params }) {
  return <FullArchivePage type="blog" kind="year" params={await params} />;
}
