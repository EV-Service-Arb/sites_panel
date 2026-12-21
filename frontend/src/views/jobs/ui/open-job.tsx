import type { Slotted } from "../model/job";
import { AbsentScreen } from "./absent";
import { FinishScreen } from "./finish";
import { JobScreen } from "./job-screen";

export type Open = { key: string; at: "job" | "finish" | "absent" };

/** One job through its course: its screen, finishing it, or the client not there. */
export function OpenJob({ job, at, worker, now, after, go, onBack, reload }: { job: Slotted; at: Open["at"]; worker: string; now: number; after: Slotted | null; go: (j: Slotted, at?: Open["at"]) => void; onBack: () => void; reload: () => void }) {
  const back = () => go(job);
  const closedNow = () => {
    reload();
    back();
  };
  if (at === "finish") return <FinishScreen job={job} onBack={back} onPhotos={reload} onClosed={closedNow} />;
  if (at === "absent") return <AbsentScreen job={job} now={now} onBack={back} onPhotos={reload} onClosed={closedNow} />;
  return <JobScreen job={job} worker={worker} now={now} after={after} onBack={onBack} onOpen={(j) => go(j)} onFinish={() => go(job, "finish")} onAbsent={() => go(job, "absent")} reload={reload} />;
}

/** Below the last row on a phone: the tab bar's height, so it covers nothing. */
export const TabBarRoom = () => <div aria-hidden className="h-16 md:hidden" />;
