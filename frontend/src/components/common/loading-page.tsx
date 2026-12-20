import { LoadingContainer } from "@/components/common/loading-container";
import { TheHeader } from "@/components/common/the-header";

export function LoadingPage() {
  return (
    <main className="relative min-h-dvh">
      <TheHeader items={[]} />
      <LoadingContainer />
    </main>
  );
}
