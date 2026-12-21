import { cn } from "@evinvest/uikit";
import { ImageOff } from "lucide-react";
import { useState } from "react";

import type { JobPhoto } from "@/shared/api/schema";

/** A job's photo as a square tile, its time on it; one whose bytes are gone (purged, 410) says so. */
export function PhotoTile({ photo, src, at, className }: { photo: JobPhoto; src: string; at: string; className?: string }) {
  const [gone, setGone] = useState(photo.purged);
  return (
    <a
      href={gone ? undefined : src}
      target="_blank"
      rel="noreferrer"
      className={cn("relative flex aspect-square flex-col items-center justify-center overflow-hidden rounded-lg bg-muted", className)}
    >
      {gone ? <ImageOff aria-hidden className="size-5 text-ink-faint" /> : <img src={src} alt="" loading="lazy" onError={() => setGone(true)} className="absolute inset-0 size-full object-cover" />}
      <span className="absolute bottom-1 rounded bg-black/60 px-1 font-mono text-caption text-white">{at}</span>
    </a>
  );
}
