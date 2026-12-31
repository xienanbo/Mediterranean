import { JenkinsPanel } from "./release/JenkinsPanel";
import { GitRepoPanel } from "./release/GitRepoPanel";

export type ReleaseMode = "gitlab" | "jenkins";

export default function ReleaseView({
  mode,
  selectedRepoId = null,
  selectedGroupKey = null,
  selectedJobId = null,
  onSelectJob,
}: {
  mode: ReleaseMode;
  selectedRepoId?: string | null;
  selectedGroupKey?: string | null;
  selectedJobId?: string | null;
  onSelectJob?: (jobId: string | null, groupKey: string | null) => void;
  onDataChanged?: () => void;
}) {
  if (mode === "jenkins") {
    return (
      <JenkinsPanel
        selectedGroupKey={selectedGroupKey}
        selectedJobId={selectedJobId}
        onSelectJob={onSelectJob}
      />
    );
  }
  return <GitRepoPanel selectedRepoId={selectedRepoId} />;
}
