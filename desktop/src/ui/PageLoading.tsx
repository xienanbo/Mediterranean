export function PageLoading({ label = "加载中…" }: { label?: string }) {
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-8 text-xs text-slate-500">
      {label}
    </div>
  );
}
