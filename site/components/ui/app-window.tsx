// A window of the app, drawn on the page: the object every demo lives in, so
// the hero, the restart demo and the night demo read as the same app. The
// inside uses the app's own colors (--app-*) and JetBrains Mono, as the app
// does; the page's brand stays outside the frame.
//
//   <AppWindow title="kennel" path="~/Coding/kennel" status={<StatusMark status="running" />} meta="1 MB">
//     ...sidebar and pane...
//   </AppWindow>

export function AppWindow({
  title,
  path,
  status,
  meta,
  glow,
  className = "",
  bodyClassName = "",
  children,
}: {
  /** The pane header's title; leave out for a frame with no header. */
  title?: string;
  path?: string;
  status?: React.ReactNode;
  meta?: React.ReactNode;
  /** Porchlight on the page under the window, at this point (CSS position). */
  glow?: { x: string; y: string };
  className?: string;
  bodyClassName?: string;
  children: React.ReactNode;
}) {
  return (
    <div className={`relative ${className}`}>
      {glow && (
        <div
          aria-hidden
          className="porch-glow -z-[1]"
          style={{ "--glow-x": glow.x, "--glow-y": glow.y } as React.CSSProperties}
        />
      )}
      <div className="window relative overflow-hidden text-app-fg">
        {title && (
          <div className="flex h-9 items-center gap-2 border-b border-app-line px-3.5 font-term text-[12px]">
            <span className="font-semibold text-app-fg">{title}</span>
            {path && <span className="truncate text-app-muted">{path}</span>}
            {status && <span className="ml-1 flex items-center gap-1.5 text-app-muted">{status}</span>}
            {meta && <span className="text-app-muted">{meta}</span>}
          </div>
        )}
        <div className={bodyClassName}>{children}</div>
      </div>
    </div>
  );
}
