import { useT } from "@/shared/i18n";
import { EmptyState } from "@/shared/ui/empty-state";

/** A view the API serves and the screens do not draw yet. */
export function SoonView() {
  const t = useT();
  return <EmptyState className="m-6" title={t("state.soon")} />;
}
